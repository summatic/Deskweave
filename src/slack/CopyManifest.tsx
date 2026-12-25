import { useState } from "react";
import { appManifest } from "./manifest.ts";

/** Shows what the Slack app is made from, and copies it. */
export function CopyManifest({ sending }: { sending: boolean }) {
  const text = appManifest(sending);
  // The text that was copied, because the choice above can change it afterwards.
  const [copied, setCopied] = useState("");
  const [error, setError] = useState("");

  async function copy() {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(text);
      setError("");
    } catch (reason) {
      setError(`복사하지 못했습니다. 아래 내용을 직접 골라 복사하세요. (${String(reason)})`);
    }
  }

  return (
    <div className="slack-manifest">
      <button type="button" onClick={copy}>
        {copied === text ? "복사했습니다" : "manifest 복사"}
      </button>
      {error && <p className="error">{error}</p>}
      <pre className="code" tabIndex={0} aria-label="Slack 앱 manifest">
        {text}
      </pre>
    </div>
  );
}
