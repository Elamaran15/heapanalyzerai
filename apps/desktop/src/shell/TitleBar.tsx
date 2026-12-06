import type { ReactNode } from "react";
import { Moon, Sun, SunMoon } from "lucide-react";
import { usePrefs, type ThemePref } from "../state/prefs";
import logo from "../assets/logo.svg";

const NEXT: Record<ThemePref, ThemePref> = { system: "dark", dark: "light", light: "system" };
const LABEL: Record<ThemePref, string> = { system: "Theme: follow system", dark: "Theme: dark", light: "Theme: light" };
const ICON = { system: SunMoon, dark: Moon, light: Sun };

export function TitleBar({ dump, busy, children }: { dump?: string; busy?: string | null; children?: ReactNode }) {
  const theme = usePrefs((s) => s.theme);
  const setTheme = usePrefs((s) => s.setTheme);
  const Icon = ICON[theme];
  const cut = dump ? Math.max(dump.lastIndexOf("/"), dump.lastIndexOf("\\")) + 1 : 0;
  return (
    <header className="shell-title">
      <span className="shell-brand">
        <img src={logo} alt="" width={22} height={22} />
        <span className="shell-brand-name">
          Heap-Analyzer <span className="mark">AI</span>
        </span>
      </span>
      {children}
      {dump && (
        <span className="shell-file" title={dump}>
          <span className="shell-file-name">{dump.slice(cut)}</span>
          {/* The bidi isolate keeps the path's own direction inside the rtl ellipsis box. */}
          <span className="shell-file-dir"><bdi>{dump.slice(0, cut)}</bdi></span>
        </span>
      )}
      <span className="ml-auto flex items-center gap-2">
        {busy && <span role="status">{busy}</span>}
        <button className="btn btn-ghost btn-icon" onClick={() => setTheme(NEXT[theme])} aria-label={`${LABEL[theme]}. Change theme`} title={LABEL[theme]}>
          <Icon size={16} strokeWidth={1.75} aria-hidden="true" />
        </button>
      </span>
    </header>
  );
}
