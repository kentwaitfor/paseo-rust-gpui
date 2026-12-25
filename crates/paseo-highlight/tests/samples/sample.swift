#!/usr/bin/swift
import Foundation
/* A comment /* in another */ one */
@available(iOS 15, *) @objc
public final class Point<T: Numeric>: NSObject, `Protocol` {
    private var x: Int = 0b1010_0001, y = -0xFF.8p-3, z = 0o17, w = 1_000.5e-10
    let name: String? = nil // the name
    static func make(_ `default`: Int..., with other: inout [String: Any]) throws -> Self { self }
    init?(x: Double) { super.init(); guard x > 0 else { return nil } }
}
extension Array where Element == Int { func sum() -> Int { reduce(0) { $0 + $1 } } }
#if DEBUG
let text = "Hello \(name.map { "nested \($0) (x)" } ?? "none") \"quoted\" \\ \u{1F600}"
#endif
let long = """
    Lines "with" quotes and \(1 + (2 * 3)) and \
    more ""
    """
let single = 'a' + "open \(a[1])
let .foo = bar.baz.`class`.$0; for i in 0...10 where i % 2 == 0 { print(i) }
var func struct enum typealias a = b, c = #selector(tap(_:))
async let v = await try! fetch() as? UInt8; actor A { nonisolated var d: Never }
let /* between */ q = 1
let
  r = 2, é = 3
