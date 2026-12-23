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
export const InboxIcon = () => <Icon path="M2.5 9.5 4.5 3.5h7l2 6v3h-11zM2.5 9.5h3l1 1.5h3l1-1.5h3" />;
export const SettingsIcon = () => (
  <Icon path="M2.5 5h6M12.5 5h1M10.5 3v4M2.5 11h1M7.5 11h6M5.5 9v4" />
);

/** The letter D from the app icon: one thread for the personal window and one for the work window, hooked together. */
export function Logo({ personal, work }: { personal: string; work: string }) {
  return (
    <svg className="logo" viewBox="0 0 16 16" aria-hidden="true">
      <path fill={personal} d="M0 5H4V12H8A4 4 0 0 0 10.45 11.16L13.29 14A8 8 0 0 1 8 16H1.3A1.3 1.3 0 0 1 0 14.7Z" />
      <path fill={work} d="M1.3 0H8A8 8 0 0 1 14 13.29L11.16 10.45A4 4 0 0 0 8 4H0V1.3A1.3 1.3 0 0 1 1.3 0Z" />
    </svg>
  );
}
