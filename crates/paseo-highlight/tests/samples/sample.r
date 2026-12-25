# A comment
x <- c(1, 2.5, 0xFFL, 1e-5, .5, 10L, NA, Inf) ; y <<- NULL
greet <- function(name = "World", ...) {
  if (is.null(name) || !TRUE) return(invisible(NULL)) else if (x %in% y) next
  text <- paste0("Hello, \"", name, '\x41 \u00e9 \U{1F600} \n \101', "over
lines")
  for (i in seq_len(10)) { print(i %% 2); while (FALSE) break; repeat { } }
  `odd name`$field@slot[["k"]] -> z; ~ y + x:z; -5 ->> w; ..1; ...; a %+ b
  list(a = 1, b = quote(x)); base::eval(parse(text = "1"))
  \(x) x^2 |> f(); ' open \' and \u{12
}
é = 5
