export interface Message {
  ts: string;
  author: string;
  /** Where Slack keeps the picture of the author. */
  photo: string | null;
  via: string | null;
  text: string;
  files: string[];
  replies: number;
  link: string;
}

/** Messages oldest first, without gaps. `hasMore` says whether Slack has older ones. */
export interface Feed {
  messages: Message[];
  hasMore: boolean;
}

/** The newest page replaces what it covers, so edited and deleted messages are corrected too. */
export function withNewest(feed: Feed, page: Feed): Feed {
  const first = page.messages[0];
  const last = feed.messages.at(-1);
  const connects = first && last && first.ts <= last.ts;
  if (!connects) return page;
  const older = feed.messages.filter((message) => message.ts < first.ts);
  return older.length === 0
    ? page
    : { messages: [...older, ...page.messages], hasMore: feed.hasMore };
}

export function withOlder(feed: Feed, page: Feed): Feed {
  return { messages: [...page.messages, ...feed.messages], hasMore: page.hasMore };
}
