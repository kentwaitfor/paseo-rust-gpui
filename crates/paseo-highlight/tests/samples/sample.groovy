#!/usr/bin/env groovy
package com.example
import static java.lang.Math.*
/* A comment
   over lines */
@Grab('a:b:1.0') @a.b.C
abstract class Point<T> implements Serializable {
    final def x = 0xFF, y = 1.5e-3f, z = 10G; private String name = null
    def greet(String who = 'it\'s') { return "Hello ${who.toUpperCase() + { [a: 1] }("k")}, $who.name.first. \$x $1 $" }
    static main(args) { println "a" + '' + """Three "quotes" $x
      ${args.collect { it * 2 }} lines""" + '''also
      three''' }
    def pattern = /a\/b+$/; def half = x / 2; if (x =~ /[a-z]/ || y ==~ '') { }
}
plugins { id 'java' version "1.0" }
dependencies { implementation(project(":core")) { exclude group: 'x', module: "y" } }
task build(type: Copy) { doLast { -> println it?.name ?: true } } // end
list.each { k, v -> print "$k: ${v}" }; def open = "open
more" ; this.class; return /x/; switch (a) { case 1: break; default: x << 1 }
