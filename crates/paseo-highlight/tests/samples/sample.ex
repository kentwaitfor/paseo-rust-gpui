# A comment
defmodule Example.Greeter do
  @moduledoc """
  Docs with `code` and #{@interpolated} \
  text "quotes"
  """
  use GenServer, restart: :temporary; alias Example.{One, Two}; import Bitwise, only: [band: 2]
  @doc ~S(A \d doc) ; @doc false
  @spec greet(String.t(), keyword) :: {:ok, integer} | {:error, term}
  @timeout 5_000
  defstruct [:name, age: 0x1F, ratio: 1.5e-3, "quoted key": ?a, char: ?\n]
  def greet(name, opts \\ []) when is_binary(name) and not is_nil(opts) do
    %{name: n, "key" => v} = map = %__MODULE__{name: name}
    text = "Hello #{name |> String.upcase() |> then(&"nested #{&1}")} \"q\" \u00e9 \\"
    'charlist #{x}' ++ ~w(a b #{c})a ++ ~r/a\/b+#{d}/iu ++ ~s|x| ++ ~W[no #{x}] ++ ~D"2024-01-01" ++ ~s{a} ++ ~c<b>
    case v do
      x when x in [1, 2] -> x + 1
      :atom! -> :"quoted #{atom}"
      _unused -> nil
    end
    with {:ok, a} <- fetch(b), true <- a >= 0b11 or a != 0o17 do a else e -> raise "x" end
    fun = fn a, b -> a <> b end; fun.(1, -2); &Mod.fun/2; &(&1 + 1); not a not in b; a..b//2; <<x::size(8), rest::binary>>
    name
    |> foo
    && bar and
      baz do
    end
  rescue e in RuntimeError -> reraise e, __STACKTRACE__
  after :done
  end
  defp private?, do: if(x, do: :yes, else: :no)
  defmacro mac(é, _), do: quote(do: unquote(é) + ... ); @ attr; a - b; a -b; a - -b; @before_compile Foo
  ~s"""
  heredoc #{x}
  """; defguard is_even(x) when rem(x, 2) == 0; x.y.z(); x[:a][0]; Foo.bar baz, 1; Foo."quoted"(); !x; ^y
  def a + b, do: 1; def unquote(name)(), do: 1; try do throw :x catch :exit, _ -> 1 end
  "open #{a
end
