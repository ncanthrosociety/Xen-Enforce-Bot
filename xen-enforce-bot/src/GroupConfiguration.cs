using System;
using System.Collections.Generic;
using System.Data;

namespace XenfbotDN {
    public static class GroupConfiguration {
        private static readonly Dictionary<long, GroupConfigurationObject> cache =
            new Dictionary<long, GroupConfigurationObject>();

        // Returns null if the group has no settings yet.
        public static GroupConfigurationObject queryObject(long group) {
            var data = SQL.QueryOrThrow($"SELECT * FROM `configs` WHERE groupid={group}");
            if (data.Count == 0) {
                return null;
            }

            return new GroupConfigurationObject(group, data[0]);
        }

        // Never returns settings that were not read from the database; throws instead.
        public static GroupConfigurationObject getConfig(long group) {
            if (cache.TryGetValue(group, out var ret) && !ret.invalidated) {
                return ret;
            }

            ret = queryObject(group);
            if (ret == null) {
                // The text columns are listed because some databases have no default for them.
                SQL.NonQuery(
                    $"INSERT INTO `configs` (groupid,language,verifyask,verifymessage) VALUES({group},'en','','')",
                    out _);
                ret = queryObject(group) ??
                      throw new InvalidOperationException($"Could not create settings for group {group}.");
            }

            cache[group] = ret;
            return ret;
        }
    }

    public class GroupConfigurationObject {
        private readonly DataRow data;
        public long groupID;
        public bool invalidated;

        public GroupConfigurationObject(long Gid, DataRow qData) {
            groupID = Gid;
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

        public bool modify(string col, string data) {
            invalidated = true;
            var qry =
                $"UPDATE `configs` SET `{SQL.escape(col)}`='{SQL.escape(data)}' WHERE `groupid`={groupID}"; // spooky '
            var ra = 0;
            return SQL.NonQuery(qry, out ra);
        }

        public bool modify(string col, TGMessage msg, int start) {
            var data = msg.text.Substring(start);
            invalidated = true;
            var qry =
                $"UPDATE `configs` SET `{SQL.escape(col)}`='{SQL.escape(data)}' WHERE `groupid`={groupID}"; // spooky '
            var ra = 0;
            return SQL.NonQuery(qry, out ra);
        }

        public bool modify(string col, int data) {
            invalidated = true;
            var qry =
                $"UPDATE `configs` SET `{SQL.escape(col)}`={SQL.escape(data.ToString())} WHERE `groupid`={groupID}";
            var ra = 0;
            return SQL.NonQuery(qry, out ra);
        }

        public bool modify(string col, bool data) {
            invalidated = true;
            var qry =
                $"UPDATE `configs` SET `{SQL.escape(col)}`={SQL.escape(data.ToString())} WHERE `groupid`={groupID}";
            var ra = 0;
            return SQL.NonQuery(qry, out ra);
        }
    }
}
