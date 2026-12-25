#!/usr/bin/env python
"""Doc"""
from __future__ import annotations; import os.path as p, sys
@decorator(x=1)
async def f(a: int, *args, b: str = 'x', **kw) -> dict[str, int]:
    global g; nonlocal h
    if a not in args and b is not None or not kw: pass
    elif a <= 0x1F or a != 1_000.5e3j: return {k: v for k, v in kw.items() if v}
    else:
        raise ValueError(f"bad {a!r:>{width}} {{x}} {b['c']}" rb'\x00' u"\N{BULLET}\u00e9") from None
    with open(p) as fh, lock: await x; yield from y

	# tab comment
    try: assert a, "b"
    except (A, B) as e: del a[0:1, ...]
    except* C: ...
    finally: lambda x, /, y=1, *, z: x @ y // z ** -1
class A(B, metaclass=C):
    x: int = 1; y = [i async for i in z]; z = (yield)
    def __init__(self): self.x += 1; super().__init__(); print("a", file=sys.stderr)
match x:
    case Point(x=0) | [1, *_] if y: continue
    case {"a": 1, **rest}: break
type T[K] = list[K]
print "legacy"
while (n := 1): exec("x")
s = '''long
 ' text''' + r"raw\d" + 'open
t = f'''{a + "b"}
{x}'''
