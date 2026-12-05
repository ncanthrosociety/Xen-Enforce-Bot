using System.Collections.Generic;
using System.Data;

namespace XenfbotDN {
    public static class GroupConfiguration {
        private static readonly Dictionary<long, GroupConfigurationObject> cache =
            new Dictionary<long, GroupConfigurationObject>();

        public static GroupConfigurationObject queryObject(long group) {
            var data = SQL.Query($"SELECT * FROM `configs` WHERE groupid={group}");
            if (data.Count == 0) {
                return null;
            }

            return new GroupConfigurationObject(group, data[0]);
        }

        public static GroupConfigurationObject getConfig(long group) {
            GroupConfigurationObject ret = null;
            var ok = cache.TryGetValue(group, out ret);
            if (ok) {
                if (ret.invalidated) {
                    ret = queryObject(group);
                    cache[group] = ret;
                    return ret;
                }

                return ret;
            }

            ret = queryObject(group);
            if (ret != null) {
                cache[group] = ret;
                return ret;
            }

            var ra = 0;
            // The text columns are listed because some databases have no default for them.
            ok = SQL.NonQuery(
                $"INSERT INTO `configs` (groupid,language,verifyask,verifymessage) VALUES({group},'en','','')",
                out ra);
            if (!ok) {
                Helpers.warn($"Could not create settings for group {group}: {SQL.getLastError()}");
            }

            ret = queryObject(group);
            if (ret != null) {
                cache[group] = ret;
                return ret;
            }

            return new GroupConfigurationObject(group);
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

        public GroupConfigurationObject(long Gid) {
            groupID = Gid;
        } // ugh god.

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
