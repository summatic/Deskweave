/** Small line icons, drawn on a 16-pixel grid in the colour of the text around them. */
function Icon({ path }: { path: string }) {
  return (
    <svg className="icon" viewBox="0 0 16 16" aria-hidden="true">
      <path d={path} />
    </svg>
  );
}

export const PlusIcon = () => <Icon path="M8 3v10M3 8h10" />;
export const ExpandIcon = () => <Icon path="M9.5 2.5h4v4M13.5 2.5l-4.5 4.5M6.5 13.5h-4v-4M2.5 13.5 7 9" />;
export const ShrinkIcon = () => <Icon path="M9 3v4h4M9 7l4.5-4.5M7 13V9H3M7 9l-4.5 4.5" />;
export const UpIcon = () => <Icon path="M4 10l4-4 4 4" />;
export const BackIcon = () => <Icon path="M10 4L6 8l4 4" />;
export const CloseIcon = () => <Icon path="M4 4l8 8M12 4l-8 8" />;
export const ChevronIcon = () => <Icon path="M4 6l4 4 4-4" />;
/** Puts a part of the window away. A cross would say that it closes. */
export const HideBelowIcon = () => <Icon path="M4 3.5l4 4 4-4M4 8.5l4 4 4-4" />;
export const HideLeftIcon = () => <Icon path="M12.5 4l-4 4 4 4M7.5 4l-4 4 4 4" />;
export const HideRightIcon = () => <Icon path="M3.5 4l4 4-4 4M8.5 4l4 4-4 4" />;
/** Where a part of the window lies in it. */
export const PlaceBelowIcon = () => <Icon path="M2.5 3h11v10h-11zM2.5 9h11" />;
export const PlaceLeftIcon = () => <Icon path="M2.5 3h11v10h-11zM6.5 3v10" />;
export const PlaceRightIcon = () => <Icon path="M2.5 3h11v10h-11zM9.5 3v10" />;
export const SearchIcon = () => <Icon path="M7 11.5a4.5 4.5 0 1 0 0-9 4.5 4.5 0 0 0 0 9zM10.2 10.2l3.3 3.3" />;
export const AttachIcon = () => <Icon path="M13.5 7.5l-5.6 5.6a3.2 3.2 0 0 1-4.5-4.5L9 3a2.1 2.1 0 0 1 3 3l-5.5 5.5a1.05 1.05 0 0 1-1.5-1.5l5-5" />;
export const SendIcon = () => <Icon path="M8 13V3.5M4 7l4-3.5L12 7" />;

/** The kinds of work. Workflow nodes and the work list use the same ones. */
export const WorkflowIcon = () => <Icon path="M2.5 6.5h3v3h-3zM10.5 2.5h3v3h-3zM10.5 10.5h3v3h-3zM5.5 8H8M10.5 4H8v8h2.5" />;
export const AgentIcon = () => <Icon path="M3 5.5h10v7H3zM8 5.5v-3M6 8.5v1M10 8.5v1M1.5 8v2M14.5 8v2" />;
export const SessionIcon = () => <Icon path="M3 4l4 4-4 4M8.5 12H13" />;
export const ChannelIcon = () => <Icon path="M2.5 3.5h11v7.5H7L4 13.5V11H2.5z" />;
export const ChangesIcon = () => <Icon path="M8 3v6M5 6h6M5 12.5h6" />;
export const MoreIcon = () => (
  <svg className="icon" viewBox="0 0 16 16" aria-hidden="true">
    <path strokeWidth="2" strokeLinecap="round" d="M3.5 8h.01M8 8h.01M12.5 8h.01" />
  </svg>
);
export const HistoryIcon = () => <Icon path="M3 8a5 5 0 1 0 1.5-3.5M3 2.5v3h3M8 5v3l2 1.5" />;
export const DocumentIcon = () => <Icon path="M4 2.5h5l3 3v8H4zM9 2.5v3h3M6 8.5h4M6 11h4" />;
export const CheckIcon = () => <Icon path="M2.5 8.5 6 12l7.5-8" />;
export const BookIcon = () => <Icon path="M8 4.5c-1.5-1-3.5-1-5.5-1V12c2 0 4 0 5.5 1 1.5-1 3.5-1 5.5-1V3.5c-2 0-4 0-5.5 1zM8 4.5V13" />;
export const CalendarIcon = () => <Icon path="M2.5 4h11v9.5h-11zM2.5 7h11M5.5 2.5v3M10.5 2.5v3" />;
export const BranchIcon = () => (
  <Icon path="M5 5.5v5M5 5.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3zM5 13.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3zM11 6.5a1.5 1.5 0 1 0 0-3 1.5 1.5 0 0 0 0 3zM11 6.5c0 2.5-3 2-6 4" />
);
export const IssueIcon = () => <Icon path="M8 13.5a5.5 5.5 0 1 0 0-11 5.5 5.5 0 0 0 0 11zM8 7.5v1" />;
export const RefreshIcon = () => <Icon path="M13 8a5 5 0 1 1-1.5-3.5M13 2.5v3h-3" />;
export const BrowserIcon = () => <Icon path="M2.5 3.5h11v9h-11zM2.5 6h11M4.5 4.75h1" />;
export const FolderIcon = () => <Icon path="M2.5 3.5h4L8 5.5h5.5v7h-11z" />;
export const PhoneIcon = () => <Icon path="M4.5 2.5h7v11h-7zM7 11.5h2" />;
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
