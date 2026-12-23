/** The colours of each theme. No DOM here, so that the tests can check them. */

export interface Theme {
  id: string;
  name: string;
  type: "dark" | "light";
  colors: {
    /** Behind text and terminals. */
    bg: string;
    /** Bars, the sidebar and menus. */
    chrome: string;
    /** Buttons, and what is hovered or selected. */
    raised: string;
    line: string;
    text: string;
    muted: string;
    /** The thread colour of each window. */
    personal: string;
    work: string;
    error: string;
  };
  /** The 16 terminal colours, black to white and then bright black to bright white. */
  ansi: string;
}

export const THEMES: Theme[] = [
  {
    id: "ink",
    name: "먹",
    type: "dark",
    colors: {
      bg: "#17181b",
      chrome: "#1f2125",
      raised: "#2b2e34",
      line: "#33363d",
      text: "#e3e4e6",
      muted: "#9a9ea8",
      personal: "#7aa7e8",
      work: "#f0ae4a",
      error: "#f08a80",
    },
    ansi: "#2b2e34 #e8776c #8fbf7f #f0ae4a #7aa7e8 #c792c9 #6fbfb8 #cfd1d6 #6d727d #f08a80 #a8d398 #f6c475 #9dc0f2 #dbadd9 #8fd4cd #f4f5f6",
  },
  {
    id: "cotton",
    name: "무명",
    type: "light",
    colors: {
      bg: "#fbfbfa",
      chrome: "#f0f1ef",
      raised: "#e2e4e1",
      line: "#d5d8d4",
      text: "#24262a",
      muted: "#5c6169",
      personal: "#2f62ae",
      work: "#8f5300",
      error: "#b3362b",
    },
    ansi: "#24262a #b3362b #3f7a34 #8f5300 #2f62ae #8a3f8c #1f7770 #6b7078 #5c6169 #c9493d #4f8f43 #a96a10 #4478c6 #a256a4 #2f8c84 #8b9098",
  },
  {
    id: "catppuccin-mocha",
    name: "Catppuccin Mocha",
    type: "dark",
    colors: {
      bg: "#1e1e2e",
      chrome: "#181825",
      raised: "#313244",
      line: "#313244",
      text: "#cdd6f4",
      muted: "#a6adc8",
      personal: "#89b4fa",
      work: "#fab387",
      error: "#f38ba8",
    },
    ansi: "#45475a #f38ba8 #a6e3a1 #f9e2af #89b4fa #f5c2e7 #94e2d5 #bac2de #7f849c #f38ba8 #a6e3a1 #f9e2af #89b4fa #f5c2e7 #94e2d5 #a6adc8",
  },
  {
    id: "dracula",
    name: "Dracula",
    type: "dark",
    colors: {
      bg: "#282a36",
      chrome: "#21222c",
      raised: "#44475a",
      line: "#3b3d4d",
      text: "#f8f8f2",
      muted: "#a9b0cc",
      personal: "#8be9fd",
      work: "#ffb86c",
      error: "#ff8080",
    },
    ansi: "#21222c #ff5555 #50fa7b #f1fa8c #bd93f9 #ff79c6 #8be9fd #f8f8f2 #6272a4 #ff6e6e #69ff94 #ffffa5 #d6acff #ff92df #a4ffff #ffffff",
  },
  {
    id: "gruvbox-dark",
    name: "Gruvbox Dark",
    type: "dark",
    colors: {
      bg: "#282828",
      chrome: "#1d2021",
      raised: "#3c3836",
      line: "#3c3836",
      text: "#ebdbb2",
      muted: "#bdae93",
      personal: "#83a598",
      work: "#fabd2f",
      error: "#fe8019",
    },
    ansi: "#282828 #cc241d #98971a #d79921 #458588 #b16286 #689d6a #a89984 #928374 #fb4934 #b8bb26 #fabd2f #83a598 #d3869b #8ec07c #ebdbb2",
  },
  {
    id: "nord",
    name: "Nord",
    type: "dark",
    colors: {
      bg: "#2e3440",
      chrome: "#272c36",
      raised: "#3b4252",
      line: "#434c5e",
      text: "#e5e9f0",
      muted: "#aeb7c8",
      personal: "#88c0d0",
      work: "#ebcb8b",
      error: "#e39aa2",
    },
    ansi: "#3b4252 #bf616a #a3be8c #ebcb8b #81a1c1 #b48ead #88c0d0 #e5e9f0 #7b88a1 #bf616a #a3be8c #ebcb8b #81a1c1 #b48ead #8fbcbb #eceff4",
  },
  {
    id: "tokyo-night",
    name: "Tokyo Night",
    type: "dark",
    colors: {
      bg: "#1a1b26",
      chrome: "#16161e",
      raised: "#292e42",
      line: "#292e42",
      text: "#c0caf5",
      muted: "#a9b1d6",
      personal: "#7aa2f7",
      work: "#ff9e64",
      error: "#f7768e",
    },
    ansi: "#15161e #f7768e #9ece6a #e0af68 #7aa2f7 #bb9af7 #7dcfff #a9b1d6 #737aa2 #f7768e #9ece6a #e0af68 #7aa2f7 #bb9af7 #7dcfff #c0caf5",
  },
  {
    id: "catppuccin-latte",
    name: "Catppuccin Latte",
    type: "light",
    colors: {
      bg: "#eff1f5",
      chrome: "#e6e9ef",
      raised: "#ccd0da",
      line: "#ccd0da",
      text: "#4c4f69",
      muted: "#5c5f77",
      personal: "#1a56d6",
      work: "#a84300",
      error: "#c00d34",
    },
    ansi: "#5c5f77 #d20f39 #40a02b #df8e1d #1e66f5 #ea76cb #179299 #acb0be #6c6f85 #d20f39 #40a02b #df8e1d #1e66f5 #ea76cb #179299 #bcc0cc",
  },
  {
    id: "github-light",
    name: "GitHub Light",
    type: "light",
    colors: {
      bg: "#ffffff",
      chrome: "#f6f8fa",
      raised: "#e6eaef",
      line: "#d1d9e0",
      text: "#1f2328",
      muted: "#59636e",
      personal: "#0969da",
      work: "#9a4a00",
      error: "#cf222e",
    },
    ansi: "#24292f #cf222e #116329 #4d2d00 #0969da #8250df #1b7c83 #6e7781 #57606a #a40e26 #1a7f37 #633c01 #218bff #a475f9 #3192aa #8c959f",
  },
  {
    id: "solarized-light",
    name: "Solarized Light",
    type: "light",
    colors: {
      bg: "#fdf6e3",
      chrome: "#eee8d5",
      raised: "#ded8c5",
      line: "#d9d2bf",
      text: "#073642",
      muted: "#526870",
      personal: "#1a669e",
      work: "#8c5d00",
      error: "#b82421",
    },
    ansi: "#073642 #dc322f #859900 #b58900 #268bd2 #d33682 #2aa198 #eee8d5 #002b36 #cb4b16 #586e75 #657b83 #839496 #6c71c4 #93a1a1 #fdf6e3",
  },
];

function luminance(hex: string): number {
  const [r, g, b] = [1, 3, 5].map((at) => {
    const value = Number.parseInt(hex.slice(at, at + 2), 16) / 255;
    return value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a: string, b: string): number {
  const [light, dark] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (light + 0.05) / (dark + 0.05);
}

/** What CSS's color-mix does in sRGB. */
function mix(a: string, b: string, share: number): string {
  const channels = [1, 3, 5].map((at) => {
    const [x, y] = [a, b].map((hex) => Number.parseInt(hex.slice(at, at + 2), 16));
    return Math.round(x * share + y * (1 - share)).toString(16).padStart(2, "0");
  });
  return `#${channels.join("")}`;
}

/**
 * The colours of the states, from the theme's terminal green, yellow and cyan. Those are not made for
 * small text, so each moves towards the text colour until it can be read everywhere.
 */
export function stateColors({ colors, ansi }: Theme): Record<"running" | "feedback" | "done", string> {
  const palette = ansi.split(" ");
  const readable = (color: string) => {
    for (let share = 1; share > 0; share -= 0.05) {
      const ink = mix(color, colors.text, share);
      const least = Math.min(contrast(ink, colors.bg), contrast(ink, colors.chrome));
      if (least >= 4.5 && contrast(ink, colors.raised) >= 3.5) return ink;
    }
    return colors.text;
  };
  return { running: readable(palette[6]), feedback: readable(palette[3]), done: readable(palette[2]) };
}

const DEFAULTS = { dark: "ink", light: "cotton" };

/** The theme for a saved choice. Anything unknown, such as "system", follows the system. */
export function themeFor(choice: string, systemIsDark: boolean): Theme {
  const wanted = THEMES.find(({ id }) => id === choice);
  return wanted ?? THEMES.find(({ id }) => id === DEFAULTS[systemIsDark ? "dark" : "light"])!;
}

const ANSI_NAMES = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];

/** The same colours in the shape that xterm takes. */
export function terminalColors({ colors, ansi }: Theme, accent: string): Record<string, string> {
  const names = [...ANSI_NAMES, ...ANSI_NAMES.map((name) => `bright${name[0].toUpperCase()}${name.slice(1)}`)];
  const palette = ansi.split(" ");
  return {
    background: colors.bg,
    foreground: colors.text,
    cursor: accent,
    cursorAccent: colors.bg,
    selectionBackground: `${accent}4d`,
    ...Object.fromEntries(names.map((name, index) => [name, palette[index]])),
  };
}
