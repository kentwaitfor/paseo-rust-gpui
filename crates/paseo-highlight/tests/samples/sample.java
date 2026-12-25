package a.b; import java.util.*; import static x.Y.*;
/** Doc */ @Deprecated(since="9") public final class A<T extends B & C> implements D {
  private static final int X = 0xFFL, Y = 1_000; char c = '\n'; String t = """
     text \" block """;
  @Override public <R> R f(int... a) throws E { for (int i = 0; i < 10; i++) { if (a[i] >= 5) continue; else break; }
    switch (x) { case 1 -> y(); default: z(); } Runnable r = () -> this.g(super::h); return (R) new A<>() {}; }
  enum E { A, B(1) { }; } interface I { default void m() {} } record P(int x, String y) {}
  static { synchronized (this) { try { throw new X(); } catch (A | B e) { } finally { assert true : null; } } }
}
