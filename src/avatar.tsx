import { useState } from "react";

/** The picture of who wrote something, or the first letter of the name. The name itself stands beside it. */
export function Avatar({ name, photo }: { name: string; photo?: string | null }) {
  const [missing, setMissing] = useState("");
  return (
    <span className="avatar" aria-hidden>
      {photo && photo !== missing ? <img src={photo} alt="" onError={() => setMissing(photo)} /> : [...name.trim()][0]}
    </span>
  );
}
