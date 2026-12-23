import { DocumentPane, type DocumentParams, newestFirst } from "../documents/DocumentPane.tsx";
import { definePane } from "../pane.ts";

export default definePane<DocumentParams>({
  title: "Artifacts",
  area: "side",
  component: (props) => (
    <DocumentPane
      {...props}
      source="artifacts"
      order={newestFirst}
      empty="에이전트가 만든 HTML과 Markdown 문서가 여기에 나타납니다."
    />
  ),
});
