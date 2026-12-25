# A small guide # to *things*

Some text with *emphasis*, **strong text**, ***both***, __strong__ and _emphasis_, `code`, ``code with ` in it``.
A line that ends in two spaces  
and one that ends in a backslash\
with \*escaped\* signs, &amp; &#35; &#x1F600; entities and a snake_case_name.

Heading one with `code`
=======================

Heading *two*
---

## Closed heading ##
####### Seven signs

> A quote with a [link](https://example.com/a_(b) "A title"), and ![an *image*](<images/a b.png> 'Title')
> that goes on.
continued without a mark
> > Nested, with <https://example.com/x?y=1>, <someone@example.com> and [a reference][guide].
>
> - a list in the quote
>
>       code in the list

* one
* two
  * nested *a
    b* c
  * more

    A paragraph in an item.
+ another list
  1. first
  2. second
  10) other marks

- [ ] a task
- [x] done

***
_ _ _

```ts title="a.ts"
const x: number = 1; // no colors in here

export { x };
```

~~~
not closed by ```
~~~

    indented code
	with a tab

    after a gap

[guide]: https://example.com/guide "The
guide"
[other]: <https://example.com/a b> (title)
[broken]: https://example.com "title" more

<div class="note" id=x>
  *not emphasis*
</div>

<!-- a comment
over lines -->

<?php echo 1; ?>

Inline <b class="x">html</b>, <!-- comment --> and <br/>, 2 < 3.

| Name | Value |
| :--- | ----: |
| `a`  | **1** |

Emoji 😀*x*😀 and „*quotes*“, **a*b**c*, *a**b*, [not a link], [ ], [a](b "c' d).
[link with [brackets] and *emphasis](/url)* text
