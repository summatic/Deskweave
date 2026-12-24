import { DocumentPane, type DocumentParams, newestFirst } from "../documents/DocumentPane.tsx";
import { SaveToDrive } from "../drive/SaveToDrive.tsx";
import { definePane, type PaneProps } from "../pane.ts";
import { latestResults, taskOfFile } from "../results/model.ts";
import { useChat } from "../secretary/store.ts";

function ArtifactsPane(props: PaneProps<DocumentParams>) {
  const { tasks } = useChat();
  return (
    <DocumentPane
      {...props}
      source="artifacts"
      order={newestFirst}
      empty="에이전트가 만든 HTML과 Markdown 문서가 여기에 나타납니다."
      only={(entries) => latestResults(entries, tasks)}
      titleOf={(path) => {
        const task = taskOfFile(tasks, path);
        return task && `결과: ${task.title}`;
      }}
      actions={(path) => {
        const task = taskOfFile(tasks, path);
        return (
          <>
            {task && <button onClick={() => props.open("task-result", { task: task.id })}>코멘트와 버전</button>}
            <SaveToDrive key={path} path={path} visible={props.visible} notify={props.notify} />
          </>
        );
      }}
    />
  );
}

export default definePane<DocumentParams>({ title: "Artifacts", component: ArtifactsPane });
