export function View({ items, onPress }: Props) {
  const [open, setOpen] = useState<boolean>(false);
  const pick = <T extends object>(value: T) => value, other = <T,>(value: T) => value;
  return (
    <>
      <Screen.Header title="A &amp; B" {...rest} style={{ flex: 1 }} disabled data-id='x'>
        {/* note */} text &nbsp; {items.map((item) => <Row key={item.id}>{item.name}</Row>)}
        {open && <svg:path d="M0" />}
      </Screen.Header>
    </>
  );
}
