import { byPath, DocumentPane, type DocumentParams } from "../documents/DocumentPane.tsx";
import { SyncPanel } from "../documents/SyncPanel.tsx";
import { definePane } from "../pane.ts";

export default definePane<DocumentParams>({
  title: "Second brain",
  component: (props) => (
    <DocumentPane
      {...props}
      source="brain"
      order={byPath}
      empty="second brain 폴더에 Markdown 파일을 넣으면 여기에 나타납니다."
      footer={<SyncPanel visible={props.visible} notify={props.notify} />}
    />
  ),
});
