import { Icon, Logo, type IconName } from "./Icon";
import { SidebarModelCard } from "./ModelStatus";

export type Section = "home" | "images" | "videos" | "memories" | "reports" | "history" | "settings";

interface Props {
  section: Section;
  onNavigate: (section: Section) => void;
  folders: { id: string; name: string }[];
  activeFolderId: string | null;
  onOpenFolder: (id: string) => void;
  onAddFolder: () => void;
}

export const sections: { id: Section; label: string; icon: IconName }[] = [
  { id: "home", label: "Home", icon: "home" },
  { id: "images", label: "Images", icon: "image" },
  { id: "videos", label: "Videos", icon: "play" },
  { id: "memories", label: "Memories", icon: "heart" },
  { id: "reports", label: "Reports", icon: "bars" },
  { id: "history", label: "History", icon: "clock" },
  { id: "settings", label: "Settings", icon: "gear" },
];

export function Sidebar({ section, onNavigate, folders, activeFolderId, onOpenFolder, onAddFolder }: Props) {
  return (
    <nav className="sidebar" aria-label="Main">
      <div className="brand">
        <Logo size={30} />
        TidyAI
      </div>
      {sections.map((item) => (
        <button
          key={item.id}
          type="button"
          className="nav-item"
          aria-current={section === item.id ? "page" : undefined}
          onClick={() => onNavigate(item.id)}
        >
          <Icon name={item.icon} />
          {item.label}
        </button>
      ))}
      <div className="eyebrow">Folders</div>
      {folders.map((f) => (
        <button
          key={f.id}
          type="button"
          className="nav-item folder"
          aria-current={section === "home" && activeFolderId === f.id ? "true" : undefined}
          onClick={() => onOpenFolder(f.id)}
        >
          <Icon name="folder" size={16} />
          {f.name}
        </button>
      ))}
      <button type="button" className="nav-item add" onClick={onAddFolder}>
        <Icon name="plus" size={16} />
        Add folder
      </button>
      <div className="spacer" />
      <SidebarModelCard />
    </nav>
  );
}
