#nullable enable
#region Usings
using System; using static System.Math; using Json = System.Text.Json;
#endregion
namespace Example.App;
/* A comment
   over lines */
/// <summary>Doc</summary>
[Serializable, Obsolete("old", error: true)]
public abstract partial class Point<T> : Base, IEquatable<Point<T>> where T : struct, new()
{
    private readonly int _x = 0xFF_00, y = 0b1010; const double Z = 1_000.5e-3d; decimal m = 1.5m; char c = '\n', d = '\u0041';
    public string? Name { get; init; } = "World \"quoted\" \\";
    public event EventHandler<int>? Changed; public int this[int index] => _x;
    public Point(int x, params string[] args) : base(x) { this._x = x; }
    public static bool operator ==(Point<T> a, Point<T> b) => a?.Equals(b) ?? b is null;
    ~Point() { }
    public async Task<List<int>> RunAsync<TKey>(in TKey key, out int value, ref var z) where TKey : class
    {
        var text = $"Hello {Name ?? "none",10:N2} and {{braces}} {x + $"nested {y}"} \{ \n";
        var path = @"C:\path ""quoted"" "; var both = $@"a {x} ""b"" {{c}}
        next" + @$"d {y}"; var raw = """raw "text" """;
        for (int i = 0; i < 10; i++) { if (i % 2 == 0 && !done) continue; else break; }
        foreach (var (k, v) in dict) yield return k; await Task.Delay(100); goto end;
        var result = value switch { > 5 and < 10 => "a", Point { Name: "x" } p when p.X >= 1 => "b", _ => throw new Exception() };
        list.Where(x => x > 1).Select((a, b) => a + b); value ??= 1; value <<= 2; value ^= ~1; int? n = -5; checked { x-- ; }
        try { lock (this) { } } catch (Exception e) when (e.Code == 1) { } finally { unsafe { int* p = &x; } }
        end: return new() { [1] = 2, X = default, Y = typeof(int), Z = sizeof(int) }; delegate (int q) { };
#if DEBUG && !TEST
        var é = from n in numbers where n > 1 orderby n descending select new { n, Total = n * 2 };
    }
}
public record struct Pair(int A, string B = "x"); enum Kind : byte { A = 1, B, } interface IThing { void Do(); }
