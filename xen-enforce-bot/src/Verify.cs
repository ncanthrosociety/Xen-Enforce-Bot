using System;
using System.Data;
using System.Security.Cryptography;

namespace XenfbotDN {
    public class VerifyData {
        private readonly DataRow data;

        public VerifyData(DataRow qData) {
            data = qData;
        }

        public object getObject(string name) {
            if (data == null) {
                return null;
            }

            try {
                if (data[name] != null) {
                    return data[name];
                }
            }
            catch {
                return null;
            }

            return null;
        }

        public string getString(string name) {
            return (string)getObject(name);
        }

        public bool getBool(string name) {
            var odata = getObject(name);
            if (odata == null) {
                return false;
            }

            return (bool)odata;
        }

        public int getInt(string name) {
            var odata = getObject(name);
            if (odata == null) {
                return 0;
            }

            return (int)odata;
        }

        public long getLong(string name) {
            var odata = getObject(name);
            if (odata == null) {
                return 0;
            }

            return (long)odata;
        }
    }

    public static class Verify {
        private static readonly int delay = 15;
        private static int last;

        // Shorter custom welcomes are not used.
        private const int minimumWelcomeLength = 10;

        public static void runTask() {
            if (Helpers.getUnixTime() < last + delay) {
                return;
            }

            last = Helpers.getUnixTime();
            var data = SQL.QueryOrThrow("SELECT * FROM `verify` WHERE `verified`=false OR `notified`=false");

            foreach (DataRow row in data) {
                // One failing record must not hold up all the others.
                try {
                    processRecord(row);
                }
                catch (Exception E) {
                    Helpers.reportError($"verification record {row["uid"]}", E);
                }
            }
        }

        private static void processRecord(DataRow row) {
            var groupID = (long)row["group"];
            var GCO = GroupConfiguration.getConfig(groupID);
            var verified = (bool)row["verified"];
            var notified = (bool)row["notified"];
            var whenexpire = (int)row["texpire"];
            var user = (long)row["user"];
            var mid = (long)row["message"];
            var jmid = (long)row["joinmessage"];

            if (verified == false) {
                //Console.WriteLine($"{whenexpire} -- {Helpers.getUnixTime()}");
                if (whenexpire < Helpers.getUnixTime()) {
                    doRemoval(user, mid, groupID, GCO, jmid);
                }
            }
            else if ((notified == false) & verified) {
                doNotify(user, mid, groupID, GCO, jmid);
            }
        }

        public static bool checkDoubt(TGUser user, TGChat chat) {
            var dr0 =
                SQL.QueryOrThrow($"SELECT * FROM `verify_doubt` WHERE `user`={user.id} AND `group`={chat.id}");
            if (dr0.Count == 0) {
                return false;
            }

            return true;
        }

        public static void addInstance(TGUser user, TGChat chat, TGMessage assoc_message, GroupConfigurationObject GCO,
            string challenge_data, int minutes, TGMessage joinM) {
            try {
                var ra = 0;
                long messageID = 0;
                long joinMessageID = 0;
                if (assoc_message != null) {
                    messageID = assoc_message.message_id;
                }

                if (joinM != null) {
                    joinMessageID = joinM.message_id;
                }

                SQL.NonQuery($"DELETE FROM `verify` WHERE `user`={user.id} AND `group`={chat.id}", out ra);
                SQL.NonQuery(
                    $"INSERT INTO `verify` (`user`,`group`,`challenge`,`tcreated`,`texpire`,`joinmessage`,`message`) VALUES({user.id},{chat.id},'{SQL.escape(challenge_data)}',{Helpers.getUnixTime()}, {Helpers.getUnixTime() + minutes * 60},{joinMessageID},{messageID})",
                    out ra);
            }
            catch (Exception E) {
                Console.WriteLine(E.ToString());
            }
        }

        public static VerifyData getVerifyData(TGUser user, TGChat chat, TGMessage assoc_message) {
            var ra = 0;
            var messageID = 0;
            var dr0 =
                SQL.QueryOrThrow($"SELECT * FROM `verify` WHERE `user`={user.id} AND `group`={chat.id} ORDER BY `uid` DESC");
            if (dr0.Count == 0) {
                return null;
            }

            return new VerifyData(dr0[0]);
        }

        // Handles /xeverify sent as a reply: verifies the author of the replied-to message,
        // or the members it announces if it is a join message.
        public static void manualVerify(GroupConfigurationObject GCO, TGMessage command) {
            var target = command.reply_to_message;
            foreach (var user in target.new_chat_members ?? new[] { target.from }) {
                var ra = 0;
                var saved = SQL.NonQuery(
                    $"UPDATE `verify` SET `verified`=TRUE, `trusted`=TRUE, `tverified`={Helpers.getUnixTime()} WHERE `user`={user.id} AND `group`={command.chat.id}",
                    out ra);
                var result = !saved ? "config/somethingWrong" :
                    ra > 0 ? "verify/manualVerifySuccess" : "verify/manualVerifyNone";
                command.replyLocalizedMessage(GCO.getString("language"), result, Helpers.getMentionName(user));
            }
        }

        public static void doCaptcha(TGUser user, TGChat chat, GroupConfigurationObject GCO, TGMessage msg) {
            var CustomText = GCO.getString("verifyask");
            var delayDelay = GCO.getInt("verifydelay");
            var
                apiEndpoint =
                    Config.getValue(
                        "APIEndpoint"); //-- NOTE: Capital config, gets the member from the C# state for config.
            var challengeData = newChallenge();
            var actURL = Helpers.quickFormat(ref apiEndpoint, "%s", challengeData);
            var UserName = Helpers.getMentionName(user);
            TGMessage actMessage = null;
            if (CustomText != null && CustomText.Length > minimumWelcomeLength) {
                actMessage = sendFormatted(chat, UserName,
                    name => fillWelcome(CustomText, name, actURL, delayDelay));
            }

            // Fall back to the built-in welcome so the member still receives a link.
            if (actMessage == null) {
                actMessage = sendFormatted(chat, UserName,
                    name => Localization.getStringLocalized(GCO.getString("language"),
                        "captcha/userWelcome", name, delayDelay, actURL));
            }

            // Without a delivered link the member cannot verify, so they must not be put on a timer.
            if (actMessage == null) {
                Helpers.warn($"No challenge could be delivered to user {user.id} in chat {chat.id}.");
                return;
            }

            //(user, chat, actMessage, config, challengeData, delay, message)

            addInstance(user, chat, actMessage, GCO, challengeData, delayDelay, msg);
        }

        // The activation ID in the verification link: unguessable, and safe in a URL as it is.
        private static string newChallenge() {
            var bytes = new byte[16];
            using (var random = RandomNumberGenerator.Create()) {
                random.GetBytes(bytes);
            }

            return BitConverter.ToString(bytes).Replace("-", "").ToLowerInvariant();
        }

        private static string fillWelcome(string template, string name, string url, int minutes) {
            // %NAME goes last, so a name containing another placeholder is left as it is.
            return template.Replace("%ACTURL", url).Replace("%DURATION", minutes.ToString())
                .Replace("%NAME", name);
        }

        // Saves the text after the command as the welcome message, once Telegram has accepted a
        // preview of it. Returns the localization key of the reply.
        public static string setWelcomeMessage(GroupConfigurationObject GCO, TGMessage command, int start) {
            var text = command.text.Substring(start).TrimEnd();
            if (!text.Contains("%ACTURL")) {
                return "config/messageHelp";
            }

            if (text.Length <= minimumWelcomeLength) {
                return "config/messageTooShort";
            }

            var name = command.from.is_bot ? "NewMember" : Helpers.escapeHtml(Helpers.getMentionName(command.from));
            var url = Config.getValue("APIEndpoint").Replace("%s", "preview");
            var preview = fillWelcome(text, name, url, GCO.getInt("verifydelay"));
            if (Telegram.sendMessage(command.chat, preview, "HTML") == null) {
                return "config/messageRejected";
            }

            return GCO.modify("verifyask", text) ? "config/messageSet" : "config/somethingWrong";
        }

        // Tries HTML first, then the same text without formatting. The text is built from the
        // name each time, because only the HTML version needs it escaped.
        private static TGMessage sendFormatted(TGChat chat, string name, Func<string, string> text) {
            return Telegram.sendMessage(chat, text(Helpers.escapeHtml(name)), "HTML") ??
                   Telegram.sendMessage(chat, text(name));
        }

        public static void doNotify(long user, long mid, long groupID, GroupConfigurationObject GCO, long jmid) {
            var ra = 0;
            SQL.NonQuery($"UPDATE `verify` SET notified=TRUE WHERE `user`={user} AND `group`={groupID}", out ra);
            var thc = new TGChat { id = groupID };
            var thu = new TGUser { id = user };
            var thm = Telegram.getChatMember(thc, thu);
            var deleteJMID = GCO.getBool("dontdeletejoinmessage");
            if (mid != 0) {
                Telegram.deleteMessage(thc, mid);
            }

            if (jmid != 0 && deleteJMID == false) {
                Telegram.deleteMessage(thc, jmid);
            }

            root.callHook.Call("verUserVerifiedNotify", thc, thu, groupID, GCO);


            if (GCO.getBool("verifyannounce")) {
                var name = Helpers.escapeHtml(Helpers.getMentionName(thm)); // this one is sent as HTML
                var sendMsg =
                    Localization.getStringLocalized(GCO.getString("language"), "verify/userVerified", name);
                var vermsg = GCO.getString("verifymessage");

                if ((vermsg != null) & (vermsg.Length > 2)) {
                    sendMsg = vermsg;
                    sendMsg = sendMsg.Replace("%NAME", name);
                }

                var msg = Telegram.sendMessage(new TGChat { id = groupID }, sendMsg, "HTML");
                Cleanup.addMessage(msg);
            }
        }

        public static void doVerify(long user, long mid, long groupID, GroupConfigurationObject GCO) {
            var ra = 0;
            SQL.NonQuery(
                $"UPDATE `verify` SET `verified`=TRUE, `tverified`={Helpers.getUnixTime()} WHERE `user`={user} AND `group`={groupID}",
                out ra);
            root.callHook.Call("verUserVerified", user, mid, groupID, GCO);
        }

        public static void doRemoval(long user, long mid, long groupID, GroupConfigurationObject GCO, long jmid) {
            var ra = 0;
            Removals.addIncident(new TGUser { id = user }, new TGChat { id = groupID }, "VERIFYEXPIRE");
            SQL.NonQuery($"DELETE FROM `verify` WHERE `user`={user} AND `group`={groupID}", out ra);
            root.callHook.Call("verUserRemoved", user, mid, groupID, GCO, false);
            var thc = new TGChat { id = groupID };
            var thu = new TGUser { id = user };
            var thm = Telegram.getChatMember(thc, thu);
            if (mid != 0) {
                Telegram.deleteMessage(thc, mid);
            }

            if (jmid != 0) {
                Telegram.deleteMessage(thc, jmid);
            }

            Telegram.kickChatMember(thc, thu, 0);
            //Telegram.sendMessage(thc, "welcome to kicked, nobody will ever know you existed.");
            if (GCO.getBool("verifyannounce")) {
                var name = Helpers.getMentionName(thm);
                var sendMsg = Localization.getStringLocalized(GCO.getString("language"), "verify/userKicked", name);
                var msg = Telegram.sendMessage(new TGChat { id = groupID }, sendMsg);
                Cleanup.addMessage(msg);
            }
        }

        public static void doRemovalDoubt(long user, long mid, long groupID, GroupConfigurationObject GCO, long jmid) {
            var ra = 0;
            SQL.NonQuery($"DELETE FROM `verify` WHERE `user`={user} AND `group`={groupID}", out ra);
            SQL.NonQuery($"INSERT INTO `verify_doubt` (`user`,`group`) VALUES({user},{groupID})", out ra);
            Removals.addIncident(new TGUser { id = user }, new TGChat { id = groupID }, "VERIFYEXPIRE");
            root.callHook.Call("verUserRemoved", user, mid, groupID, GCO, true);
            var thc = new TGChat { id = groupID };
            var thu = new TGUser { id = user };
            var thm = Telegram.getChatMember(thc, thu);
            if (mid != 0) {
                Telegram.deleteMessage(thc, mid);
            }

            if (jmid != 0) {
                Telegram.deleteMessage(thc, jmid);
            }

            Telegram.kickChatMember(thc, thu, 120);
            if (GCO.getBool("verifyannounce")) {
                var name = Helpers.getMentionName(thm);
                var sendMsg =
                    Localization.getStringLocalized(GCO.getString("language"), "verify/userKickedDoubt", name);
                var msg = Telegram.sendMessage(new TGChat { id = groupID }, sendMsg);
                Cleanup.addMessage(msg);
            }
        }
    }
}
