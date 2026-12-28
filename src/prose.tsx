import { invoke } from "@tauri-apps/api/core";
import { type MouseEvent, useMemo, useState } from "react";
import { proseHtml } from "./prose-html.ts";

interface ProseProps {
  text: string;
  /** The user's own words. Only quotes, code and addresses get a look of their own. */
  asTyped?: boolean;
}

/** What was said in a conversation, with its Markdown shown and its links opened in the browser. */
export function Prose({ text, asTyped }: ProseProps) {
  const [error, setError] = useState("");
  /** React must not write the text anew on other changes, because that would end the user's selection. */
  const content = useMemo(() => ({ __html: proseHtml(text, asTyped) }), [text, asTyped]);

  const openLink = (event: MouseEvent) => {
    const link = (event.target as Element).closest("a");
    if (!link) return;
    // Following it would replace the whole app with that page.
    event.preventDefault();
    invoke("open_link", { url: link.getAttribute("href") }).then(
      () => setError(""),
      (reason) => setError(String(reason)),
    );
  };
  return (
    <>
      <div
        className="prose"
        data-typed={asTyped || undefined}
        onClick={openLink}
        onAuxClick={openLink}
        dangerouslySetInnerHTML={content}
      />
      {error && <p className="error" role="alert">{error}</p>}
    </>
  );
}
