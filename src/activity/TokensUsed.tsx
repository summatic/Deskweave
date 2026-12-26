import { type Tokens, tokensDetail, tokensText } from "./model.ts";

/** Behind the time of an attempt. Shows nothing if the agent did not tell. */
export function TokensUsed({ tokens }: { tokens: Tokens | null | undefined }) {
  return tokens ? <span className="muted" title={tokensDetail(tokens)}> · {tokensText(tokens)}</span> : null;
}
