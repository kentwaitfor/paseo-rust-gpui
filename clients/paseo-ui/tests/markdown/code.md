Before

```ts
export function parse(text: string): string[] {
  return text.split("\n"); // keeps empty lines, and this comment goes on until the line has to break in every window that we try
}

const count = parse("a").length + 12;
```

```
no language
	tab
```

After
