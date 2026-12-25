#!/usr/bin/lua
-- A comment
--[[ A long
comment ]] local x = 1
--[==[ With ]] and ]=] inside
]==] --[=not long
local function greet(name, ...)
  local text = "Hello, " .. name .. 'it\'s' .. "\\" .. "open \
second line" .. [[long
string]] .. [=[ a ]] b ]=]
  if not x and y ~= nil or z == 0x1F then return text:upper(), #text, 1.5e-3, 5% 2 end
  for i = 1, 10 do print(i, math.floor(i / 2), string-format, table.insert) end
  repeat goto done until true or false while false do break end ::done::
end
io.write(a[1], t["k"], a[=], os.time{}, _G, _VERSION, IPAIRS, coroutine.wrap) -- end
