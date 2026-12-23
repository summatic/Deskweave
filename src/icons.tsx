/** Small line icons, drawn on a 16-pixel grid in the colour of the text around them. */
function Icon({ path }: { path: string }) {
  return (
    <svg className="icon" viewBox="0 0 16 16" aria-hidden="true">
      <path d={path} />
    </svg>
  );
}

export const PlusIcon = () => <Icon path="M8 3v10M3 8h10" />;
export const SplitRightIcon = () => <Icon path="M2.5 3.5h11v9h-11zM8 3.5v9" />;
export const SplitBelowIcon = () => <Icon path="M2.5 3.5h11v9h-11zM2.5 8h11" />;
export const SidePanelIcon = () => <Icon path="M2.5 3.5h11v9h-11zM10 3.5v9" />;
export const SettingsIcon = () => (
  <Icon path="M2.5 5h6M12.5 5h1M10.5 3v4M2.5 11h1M7.5 11h6M5.5 9v4" />
);

/** Two threads over and under two others, as in the app icon. */
export function Weave({ warp, weft }: { warp: string; weft: string }) {
  return (
    <svg className="weave" viewBox="0 0 16 16" aria-hidden="true">
      <path fill={warp} d="M2 0h4v9H2zM2 14h4v2H2zM8 0h6v1H8zM8 8h6v8H8z" />
      <path fill={weft} d="M0 2h1v5H0zM7 2h9v5H7zM0 10h7v3H0zM15 10h1v3h-1z" />
    </svg>
  );
}
