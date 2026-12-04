export function ThreadRow(props: { title: string }) {
  const [hovered, setHovered] = createSignal(false);
  const [menuOpen, setMenuOpen] = createSignal(false);
  return (
    <Row onHover={setHovered} onContextMenu={() => setMenuOpen(true)}>
      <HoverCard open={hovered()} title={props.title} />
      <ThreadMenu open={menuOpen()} onClose={() => setMenuOpen(false)} />
    </Row>
  );
}
