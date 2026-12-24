import full from "./manifest.json" with { type: "json" };

/** The Slack app to create, as JSON. It asks for the right to send only if `sending`. */
export function appManifest(sending: boolean): string {
  if (sending) return JSON.stringify(full, null, 2);
  const { bot } = full.oauth_config.scopes;
  const reading = {
    ...full,
    display_information: { ...full.display_information, description: "Deskweave에서 고른 채널을 읽기만 합니다." },
    oauth_config: { scopes: { bot } },
  };
  return JSON.stringify(reading, null, 2);
}

/** Slack's page for a new app, with the manifest filled in. */
export function newAppUrl(sending: boolean): string {
  const compact = JSON.stringify(JSON.parse(appManifest(sending)));
  return `https://api.slack.com/apps?new_app=1&manifest_json=${encodeURIComponent(compact)}`;
}

export const APPS_URL = "https://api.slack.com/apps";
