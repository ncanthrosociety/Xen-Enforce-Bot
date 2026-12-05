using System;
using System.Collections.Generic;
using System.Threading;

namespace XenfbotDN {
    public static class botRoot {
        private static long lastUpdate;
        private static Dictionary<long, bool> groupError = new Dictionary<long, bool>();

        // Messages older than this are ignored, except joins.
        private const int maxMessageAgeSeconds = 300;

        public static void Enter() {
            while (true) {
                try {
                    processUpdates();
                    Verify.runTask();
                    Cleanup.runTask();
                }
                catch (Exception E) {
                    Helpers.reportError("main loop", E);
                    Thread.Sleep(500);
                }
            }
        }

        public static void processUpdates() {
            var up = Telegram.getUpdates(lastUpdate);
            if (up == null) {
                Console.WriteLine("TGAPI Response failure update==null");
                return;
            }

            Console.WriteLine("Updates: {0}", up.Length);

            for (var i = 0; i < up.Length; i++) {
                var currentUpdate = up[i];

                // Confirm before handling, so an update that brings the bot down is not delivered again.
                // If Telegram cannot be told, leave this and later updates for the next poll.
                if (!Telegram.acknowledgeUpdate(currentUpdate.update_id)) {
                    return;
                }

                lastUpdate = currentUpdate.update_id + 1;

                if (currentUpdate.edited_message != null) {
                    currentUpdate.message = currentUpdate.edited_message; // ahax.
                }

#if DEBUG
                //Console.WriteLine(JsonConvert.SerializeObject(currentUpdate));
#endif

                if (currentUpdate.message == null) {
                    continue;
                }

                if (isStale(currentUpdate.message)) {
                    Console.WriteLine($"Ignoring old message in update {currentUpdate.update_id}.");
                    continue;
                }

                try {
                    processIndividualUpdate(currentUpdate);
                }
                catch (Exception E) {
                    Helpers.reportError($"update {currentUpdate.update_id}", E);
                }
            }
        }

        // Joins are never stale: a late challenge starts a new timer, while a dropped one
        // would let the member in unverified.
        private static bool isStale(TGMessage msg) {
            if (msg.new_chat_members != null) {
                return false;
            }

            var lastChanged = Math.Max(msg.date, msg.edit_date);
            return Helpers.getUnixTime() - lastChanged > maxMessageAgeSeconds;
        }

        public static void processIndividualUpdate(TGUpdate update) {
            var msg = update.message;
            if (msg.from.is_bot) // Don't process updates from other bots
            {
                return;
            }

            var langcode = "en"; // default language is englsh
            var gc = GroupConfiguration.getConfig(update.message.chat.id);
            var VFD = Verify.getVerifyData(update.message.from, update.message.chat, update.message);
            var doubt = Verify.checkDoubt(update.message.from, update.message.chat);
            // Do captcha
            if (msg.new_chat_members != null) {
                var ncm = msg.new_chat_members;
                for (var i = 0; i < ncm.Length; i++) {
                    if (ncm[i].username == root.botUsername) {
                        var cl1 = Localization.getLanguageInfo(langcode);
                        var cl = Localization.getStringLocalized(langcode, "locale/currentLangName");
                        var smsg = Localization.getStringLocalized(langcode, "basic/xenfbot",
                            " BRN 'MASTER' 4.0.8 (Noodle Dragon) ", cl, cl1.authors, cl1.version,
                            "contact@ncanthrosociety.com");
                        smsg += "\n\n";
                        smsg += Localization.getStringLocalized(langcode, "basic/welcome");

                        msg.replySendMessage(smsg);
                    }

                    if (!ncm[i].is_bot) {
                        root.callHook.Call("NewChatMember", gc, msg, VFD, doubt, ncm[i]);
                    }
                }
            }

            if (msg.text != null) {
                root.callHook.Call("OnTextMessage", gc, msg, VFD, doubt);
            }

            root.callHook.Call("OnRawMessage", gc, msg, VFD, doubt);
        }
    }
}
