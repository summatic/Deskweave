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

/** The letter D from the app icon: the bar stands for the personal window and the bowl for the work window. */
export function Logo({ personal, work }: { personal: string; work: string }) {
  return (
    <svg className="logo" viewBox="0 0 16 16" aria-hidden="true">
      <rect fill={personal} x="0.5" width="4" height="16" rx="1" />
      <path fill={work} d="M5.5 0h2a8 8 0 0 1 0 16h-2v-4h2a4 4 0 0 0 0-8h-2z" />
    </svg>
  );
}
