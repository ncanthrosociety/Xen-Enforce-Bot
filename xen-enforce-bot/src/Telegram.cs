using System;
using System.Collections.Specialized;
using System.IO;
using System.Net;
using System.Text;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;

namespace XenfbotDN {
    internal static class Telegram {
        public const string tag = "xenfbot@telegram";
        private static string APIKey;
        private static string APIPath = "https://api.telegram.org/bot{0}/";
        private static JsonSerializer serializer;
        public static string lastError;

        // Points the bot at another API server. Used by the tests; unset means Telegram.
        public static void SetAPIBase(string baseUrl) {
            if (!string.IsNullOrEmpty(baseUrl)) {
                APIPath = baseUrl.TrimEnd('/') + "/bot{0}/";
                Helpers.writeOut(tag, "Using a non-default API server.");
            }
        }

        public static void SetAPIKey(string aik) {
            APIKey = aik;
            serializer = JsonSerializer.Create();
            Helpers.writeOut(tag, "API Key was updated.");
        }

        public static TGUpdate[] getUpdates(long offset) {
            var b = new NameValueCollection();
            b["offset"] = offset.ToString();

            var resp = apiGetRequest("getUpdates", b);
            if (resp.ok) {
                var rede = resp.result.CreateReader();
                var ret = serializer.Deserialize<TGUpdate[]>(rede);
                rede.Close();
                return ret;
            }

            return null;
        }

        public static TGUpdate[] getUpdates(long offset, short timeout) {
            var b = new NameValueCollection();
            b["offset"] = offset.ToString();
            b["timeout"] = timeout.ToString();
            var resp = apiGetRequest("getUpdates", b);
            if (resp.ok) {
                var rede = resp.result.CreateReader();
                var ret = serializer.Deserialize<TGUpdate[]>(rede);
                rede.Close();
                return ret;
            }

            return null;
        }

        // Asking for updates after this one tells Telegram it has been received.
        public static bool acknowledgeUpdate(long updateID) {
            var b = new NameValueCollection();
            b["offset"] = (updateID + 1).ToString();
            b["limit"] = "1";

            return apiGetRequest("getUpdates", b).ok;
        }

        public static TGChatMember getChatMember(TGChat chat, TGUser user) {
            var b = new NameValueCollection();
            b["chat_id"] = chat.id.ToString();
            b["user_id"] = user.id.ToString();

            var resp = apiGetRequest("getChatMember", b);
            if (resp.ok) {
                var rede = resp.result.CreateReader();
                var ret = serializer.Deserialize<TGChatMember>(rede);
                rede.Close();
                return ret;
            }

            return null;
        }

        public static TGChat getChat(long chat) {
            var b = new NameValueCollection();
            b["chat_id"] = chat.ToString();

            var resp = apiGetRequest("getChat", b);
            if (resp.ok) {
                var rede = resp.result.CreateReader();
                var ret = serializer.Deserialize<TGChat>(rede);
                rede.Close();
                return ret;
            }

            return null;
        }

        public static TGChat getChat(string chat) {
            var b = new NameValueCollection();
            b["chat_id"] = chat;
            Console.WriteLine(chat);
            var resp = apiGetRequest("getChat", b);
            if (resp.ok) {
                var rede = resp.result.CreateReader();
                var ret = serializer.Deserialize<TGChat>(rede);
                rede.Close();
                return ret;
            }

            return null;
        }

        public static int getNumProfilePhotos(TGUser user) {
            var b = new NameValueCollection();

            b["user_id"] = user.id.ToString();

            var resp = apiGetRequest("getUserProfilePhotos", b);
            if (resp.ok) {
                var rede = resp.result.CreateReader();
                var ret = serializer.Deserialize<TGProfilePhotos>(rede);
                rede.Close();
                return ret.total_count;
            }

            return -1;
        }


        public static bool restrictChatMember(TGChat chat, TGUser who, int secondsDuration, bool canSendmessages,
            bool canSendMedia, bool canSendMisc, bool generateLinkPreviews) {
            if (secondsDuration < 30 && secondsDuration != 0) {
                secondsDuration = 35; // Prevent accidental permaban.
            }

            var b = new NameValueCollection();
            b["chat_id"] = chat.id.ToString();
            b["user_id"] = who.id.ToString();
            b["until_date"] = (Helpers.getUnixTime() + secondsDuration).ToString();
            b["can_send_messages"] = canSendmessages.ToString();
            b["can_send_media_messages"] = canSendMedia.ToString();
            b["can_send_other_messages"] = canSendMisc.ToString();
            b["can_add_web_page_previews"] = generateLinkPreviews.ToString();
            var resp = apiGetRequest("restrictChatMember", b);

            if (resp.ok) {
                return true;
            }

            return false;
        }

        public static bool kickChatMember(TGChat chat, TGUser who, int secondsDuration) {
            if (secondsDuration < 30 && secondsDuration != 0) {
                secondsDuration = 35; // Prevent accidental permaban.
            }

            var b = new NameValueCollection();
            b["chat_id"] = chat.id.ToString();
            b["user_id"] = who.id.ToString();
            b["until_date"] = (Helpers.getUnixTime() + secondsDuration).ToString();

            var resp = apiGetRequest("kickChatMember", b);

            if (resp.ok) {
                return true;
            }

            return false;
        }

        public static bool unbanChatMember(TGChat chat, TGUser who, int secondsDuration) {
            if (secondsDuration < 30 && secondsDuration != 0) {
                secondsDuration = 35; // Prevent accidental permaban.
            }

            var b = new NameValueCollection();
            b["chat_id"] = chat.id.ToString();
            b["user_id"] = who.id.ToString();

            var resp = apiGetRequest("unbanChatMember", b);
            if (resp.ok) {
                return true;
            }

            return false;
        }

        public static TGMessage sendMessage(TGChat chat, string message) {
            return sendMessage(chat, message, null);
        }


        public static TGUser getMe() {
            var b = new NameValueCollection();
            var resp = apiGetRequest("getMe", b);

            if (resp.ok) {
                return serializer.Deserialize<TGUser>(resp.result.CreateReader());
            }

            return null;
        }

        public static bool deleteMessage(TGChat chat, long MessageID) {
            var b = new NameValueCollection();
            b["chat_id"] = chat.id.ToString();
            b["message_id"] = MessageID.ToString();

            var resp = apiGetRequest("deleteMessage", b);

            if (resp.ok) {
                return true;
            }

            return false;
        }

        public static bool deleteMessage(TGChat chat, TGMessage message) {
            var b = new NameValueCollection();
            b["chat_id"] = chat.id.ToString();
            b["message_id"] = message.message_id.ToString();

            var resp = apiGetRequest("deleteMessage", b);

            if (resp.ok) {
                return true;
            }

            return false;
        }

        // Returns null if Telegram did not accept the message; the reason is in the log.
        public static TGMessage sendMessage(TGChat chat, string message, string parse_mode) {
            var b = new NameValueCollection();

            b["chat_id"] = chat.id.ToString();
            b["text"] = message;
            if (parse_mode != null) {
                b["parse_mode"] = parse_mode;
            }

            Console.WriteLine($"Send message to {chat.id} | {message}");
            var resp = apiGetRequest("sendMessage", b);

            if (resp.ok) {
                return serializer.Deserialize<TGMessage>(resp.result.CreateReader());
            }

            return null;
        }

        // Telegram explains a refused request in the "description" field of the response body.
        private static string describeFailure(WebException failure) {
            if (failure.Response == null) {
                return failure.Status.ToString();
            }

            try {
                using (var reader = new StreamReader(failure.Response.GetResponseStream())) {
                    return (string)JObject.Parse(reader.ReadToEnd())["description"] ?? failure.Message;
                }
            }
            catch (Exception) {
                return failure.Message;
            }
        }

        public static TGResponse apiGetRequest(string req, NameValueCollection para) {
            var fullPath = string.Format(APIPath, APIKey);
            var endpoint = fullPath + req;

            using (var client = new WebClient()) {
                try {
                    var response = client.UploadValues(endpoint, para);
                    var result = Encoding.UTF8.GetString(response);
                    var tree = JObject.Parse(result);

                    return new TGResponse { ok = (bool)tree["ok"], result = tree["result"] };
                }
                catch (WebException F) {
                    lastError = describeFailure(F);
                    // The request address contains the bot token, so only the method name is logged.
                    Helpers.warn($"Telegram {req} failed: {lastError}");
                    return new TGResponse { ok = false };
                }
            }
        }
    }
}
