// Writes the original setting and app definitions as JSON: DefinitionDump <Winhance.Core.dll> <out.json>
using System.Collections; using System.Reflection; using System.Runtime.Loader; using System.Text.Encodings.Web; using System.Text.Json; using System.Text.Json.Nodes;
var dll = Path.GetFullPath(args[0]); var asm = AssemblyLoadContext.Default.LoadFromAssemblyPath(dll);
Type[] types; try { types = asm.GetTypes(); } catch (ReflectionTypeLoadException e) { types = e.Types.Where(t => t != null).ToArray(); }
JsonNode Conv(object v, int depth = 0) {
  if (v == null || depth > 9) return null;
  switch (v) { case string s: return s; case bool b: return b; case int i: return i; case uint i: return i; case long l: return l; case byte y: return y; case Enum e: return e.ToString(); case byte[] bytes: return new JsonObject { ["hex"] = Convert.ToHexString(bytes) }; }
  if (v is IDictionary d) { var o = new JsonObject(); foreach (DictionaryEntry e in d) o[e.Key.ToString()] = Conv(e.Value, depth + 1); return o; }
  if (v is IEnumerable en) { var a = new JsonArray(); foreach (var x in en) a.Add(Conv(x, depth + 1)); return a; }
  var t = v.GetType(); if (t.FullName.StartsWith("System.ValueTuple")) { var a = new JsonArray(); foreach (var f in t.GetFields()) a.Add(Conv(f.GetValue(v), depth + 1)); return a; }
  if (t.Namespace?.StartsWith("Winhance") != true) return v.ToString();
  var r = new JsonObject(); foreach (var p in t.GetProperties(BindingFlags.Public | BindingFlags.Instance)) { if (p.GetIndexParameters().Length > 0) continue; object x; try { x = p.GetValue(v); } catch { continue; } if (x == null || (x is bool b && !b) || (x is ICollection c && c.Count == 0 && x is not byte[])) continue; r[p.Name] = Conv(x, depth + 1); } return r; }
var result = new JsonObject();
foreach (var t in types.Where(t => t.IsAbstract && t.IsSealed && t.Namespace?.Contains(".Models") == true))
  foreach (var m in t.GetMethods(BindingFlags.Public | BindingFlags.Static | BindingFlags.DeclaredOnly).Where(m => m.GetParameters().Length == 0 && m.ReturnType.Name is "SettingGroup" or "ItemGroup"))
    result[t.Name + "." + m.Name] = Conv(m.Invoke(null, null));
File.WriteAllText(args[1], result.ToJsonString(new JsonSerializerOptions { WriteIndented = true, Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping, MaxDepth = 64 }));
foreach (var kv in result) Console.WriteLine($"{kv.Key} {(kv.Value["Settings"] ?? kv.Value["Items"])?.AsArray().Count}");
