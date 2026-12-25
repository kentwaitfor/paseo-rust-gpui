#!/usr/bin/env ruby
=begin
A comment with if and "quotes"
=end
require 'json'
module Greeter
  class Person < Base
    attr_accessor :name, :"quoted #{x}", :'single'
    NAMES = %w[a b c].freeze + %i(d e) + %q{a {b} c} + %Q(x #{y} z) + %(p) + %r{a/b}i + %s(sym) + %x{ls}
    def initialize(name, *args, key: 1, &block)
      @name, @@count, $global, $1, $! = name, 0, 0x1F, 0b101, 0o17, 1_000.5e-3
      super() if name.nil? || !args.empty?
    end
    def valid?; name =~ /^[a-z\/]+#{@x}$/i && a / b; end
    def self.each(&b) = @list.each { |x, y| yield x; puts "#{x} and #@name, #$global: #{y.map { |z| "n #{z}" }}" }
  end
end
list.each do |item, (a, b)|
  puts <<~EOS
    Text #{item}
  EOS
  puts <<-'RAW'; call
  raw RAW
end
unless done then x = y unless z end
while x < 5 do x += 1; end
until x.zero? do x -= 1 end
puts x ? ?a : ?\n, :+, :<<, :[], :a?, :b=, { key: 1, "s": 2, if: 3 }, ->(x) { x ** 2 }, 1..2, a&.b
case x when 1..3 then :low else nil end
%{a #{b} c}; %{open #{
d} } e
x = "open #{a["k"]} \" \
second" + `ls #{dir}` + 'it''s' \
  + y
é = @é; puts "done", __FILE__ # end
