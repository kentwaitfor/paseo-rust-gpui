export function View({ items, onPress }) {
  const [open, setOpen] = useState(false);
  const pick = (value) => value, other = (value) => value;
  return (
    <>
      <Screen.Header title="A &amp; B" {...rest} style={{ flex: 1 }} disabled data-id='x'>
        {/* note */} text &nbsp; {items.map((item) => <Row key={item.id}>{item.name}</Row>)}
        {open && <svg:path d="M0" />}
      </Screen.Header>
    </>
  );
}
