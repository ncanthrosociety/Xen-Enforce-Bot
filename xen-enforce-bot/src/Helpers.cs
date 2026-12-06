using System;
using System.Text;

namespace XenfbotDN {
    internal static class Helpers {
        public static int getUnixTime() {
            return (int)DateTime.UtcNow.Subtract(new DateTime(1970, 1, 1)).TotalSeconds;
        }

        public static void writeOut(string tag, string msg, params object[] data) {
            var w = Console.ForegroundColor;
            Console.ForegroundColor = ConsoleColor.DarkMagenta;
            Console.Write(tag);
            Console.ForegroundColor = w;
            Console.Write(": ");
            Console.WriteLine(msg, data);
        }

        public static string getMentionName(TGUser usr) {
            var name = usr.username;
            if (name == null) {
                name = usr.first_name;
                if (usr.last_name != null) {
                    name += " " + usr.last_name;
                }
            }
            else {
                name = "@" + name;
            }

            return name;
        }

        public static string getMentionName(TGChatMember usr) {
            if (usr == null) {
                return "null";
            }

            var name = usr.user.username;
            if (name == null) {
                name = usr.user.first_name;
                if (usr.user.last_name != null) {
                    name += " " + usr.user.last_name;
                }
            }
            else {
                name = "@" + name;
            }

            return name;
        }

        // For text, such as a member's name, that goes into an HTML message but is not markup.
        public static string escapeHtml(string text) {
            return text.Replace("&", "&amp;").Replace("<", "&lt;").Replace(">", "&gt;")
                .Replace("\"", "&quot;").Replace("'", "&#39;");
        }

        public static string quickFormat(ref string text, string what, string with) {
            return text.Replace(what, with);
        }


        public static void warn(string message) {
            Console.ForegroundColor = ConsoleColor.Yellow;
            Console.WriteLine(message);
            Console.ForegroundColor = ConsoleColor.White;
        }

        // Writes an error to the log and returns a short tag that can be quoted in chat.
        // Do not add Environment.StackTrace here: reading it while handling a .NET
        // exception raised through Lua crashes the process.
        public static string reportError(string context, object error) {
            var tag = Guid.NewGuid().ToString("N").Substring(0, 8);
            Console.WriteLine($"[error {tag}] {context}: {error}");
            var inner = (error as Exception)?.InnerException;
            if (inner != null) {
                Console.WriteLine($"[error {tag}] caused by: {inner}");
            }

            return tag;
        }

        //https://stackoverflow.com/questions/11743160/how-do-i-encode-and-decode-a-base64-string
        public static string Base64Encode(string plainText) {
            var plainTextBytes = Encoding.UTF8.GetBytes(plainText);
            return Convert.ToBase64String(plainTextBytes);
        }
    }
}
