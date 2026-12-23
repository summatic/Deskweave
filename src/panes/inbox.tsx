import { InboxList } from "../inbox/InboxList.tsx";
import { definePane } from "../pane.ts";

export default definePane({
  title: "내 차례",
  area: "side",
  component: ({ reveal }) => <InboxList onOpen={({ open }) => reveal(open.kind, open.params)} />,
});
