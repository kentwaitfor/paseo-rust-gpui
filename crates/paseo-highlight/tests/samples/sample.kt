package com.example.app
import kotlin.collections.*
/** Doc /* nested
 */ comment */
@Serializable data class Point<T : Any>(val x: Int = 0xFF, var y: Double = 1_000.5e-3f, val `in`: String? = null) {
    companion object { const val NAME = "a \"b\" $x and ${x + y["k"]} \\"; private lateinit var z: List<Int> }
    fun String.shout(times: Int = 2): String = this.uppercase() + "!".repeat(times)
    override suspend inline fun <reified T> get(vararg a: T): Unit { return }
}
fun main(args: Array<String>) {
    val text = """Three "quotes" ${args.size} $x
        lines \""" + 'c' + '\n' + "" + 'open
    more'
    for (i in 0 until 10 step 2) if (i !in list || i as? Int != null) println(i * 2)
    when (val x = f()) { is Foo -> 1UL; !is Bar -> 2.0F; else -> throw Exception("x") }
    val f: (Int) -> Int = { it * 2 }; f.*; interface object enum; val val a b c
    val open = "open ${x
    label@ while (true) { break@label } // end
}
