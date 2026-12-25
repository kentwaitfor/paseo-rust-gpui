<html><?php
declare(strict_types=1);
namespace App\Models;
use Foo\{Bar, Baz as Qux};
#[Attribute(1)]
abstract class User extends Model implements \JsonSerializable {
    use HasFactory;
    private const A = 0x1F, B = 1.5e3;
    public function __construct(private readonly ?string $name = null, protected int|float $x = 5) {}
    public static function make(array &$list, ...$rest): static {
        $a = <<<EOT
          Hello $name and {$this->foo['x']} \x41 \u{1F600} \101
          EOT;
        $b = <<<'RAW'
raw $x
RAW;
        $s = "a $b[0] $c->d $e?->f {$g} ${h} \n \$ [x] -> ?->";
        $n = (int) $s + ( string )$b . `ls $dir`;
        foreach ($list as $k => $v): echo $k; endforeach;
        // comment ?>
        return match(true) { $a <=> $b, 1 => new self(), default => fn($x) => $x ** 2 };
    }
}
if ($x instanceof User && !isset($y)) { goto end; } elseif ($z) {} else {}
# hash
end: print("x"); /* block */
IF (TRUE) { Echo NULL; }
?>
<b>text</b> <?= $x ?>
