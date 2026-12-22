import React, {
  useEffect,
  useRef,
  useState,
  type CSSProperties,
  type FormEvent,
} from "react";
import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { open, save } from "@tauri-apps/plugin-dialog";
import appPackage from "../package.json";
import {
  ArrowDownToLine,
  ArrowLeft,
  ArrowRight,
  ArrowUpRight,
  Box,
  Blocks,
  BookOpen,
  Check,
  ChevronDown,
  ChevronRight,
  CircleAlert,
  Clock3,
  Copy as CopyIcon,
  DatabaseBackup,
  ExternalLink,
  FolderOpen,
  Gamepad2,
  HardDrive,
  History,
  Image as ImageIcon,
  Layers3,
  LayoutGrid,
  LoaderCircle,
  Map,
  Minus,
  Plus,
  Play,
  RefreshCw,
  Search,
  Settings2,
  ShieldCheck,
  Sparkles,
  Square,
  Trash2,
  UserRound,
  X,
  Zap,
} from "lucide-react";
import { strings, type Language, type Copy } from "./i18n";
import { Select } from "./Select";
import "./style.css";

type Profile = {
  id: string;
  name: string;
  version: string;
  loader: string;
  loaderVersion: string;
  installed: boolean;
  playSeconds: number;
  lastPlayed: number | null;
};
type Settings = {
  language: Language;
  accent: string;
  ram: number;
  java: string;
  microsoftClient: string;
  autoBackup: boolean;
  autoUpdate: boolean;
  curseforgeKey: string;
};
type Account = { name: string; uuid: string; verified: number };
type AccountMode = "premium" | "offline";
type AccountSelection = {
  mode: AccountMode;
  offline: { name: string; uuid: string } | null;
};
type Snapshot = {
  profiles: Profile[];
  settings: Settings;
  curseforgeConfigured: boolean;
  account: Account | null;
  accountSelection: AccountSelection;
  online: boolean;
};
type Project = {
  id: string;
  title: string;
  description: string;
  icon: string;
  downloads: number;
  author: string;
  kind: string;
  source: string;
  installId?: string;
};
type Version = { id: string; type: string; releaseTime: string };
type UpdateReport = { available: string[]; unavailable: string[] };
type LauncherRelease = { current: string; latest: string; available: boolean; assets: { name: string; size: number; sha256: string }[] };
type Manifest = {
  latest: { release: string; snapshot: string };
  versions: Version[];
};
type Progress = { phase: string; done: number; total: number };
type Kind = "mod" | "modpack" | "shader" | "resourcepack" | "world";
type Page = "home" | "settings" | "manage" | Kind;
const defaults: Settings = {
  language: "ca",
  accent: "#ffdf89",
  ram: 4096,
  java: "",
  microsoftClient: "",
  autoBackup: true,
  autoUpdate: false,
  curseforgeKey: "",
};
const native = !!(window as Window & { __TAURI_INTERNALS__?: unknown })
  .__TAURI_INTERNALS__;
const api = <T,>(command: string, args: Record<string, unknown> = {}) =>
  invoke<T>(command, args);
const categories = [
  {
    kind: "mod",
    label: "mods",
    desc: "modDesc",
    icon: Blocks,
    color: "#a8d7ab",
  },
  {
    kind: "modpack",
    label: "modpacks",
    desc: "packDesc",
    icon: Layers3,
    color: "#ffdb91",
  },
  {
    kind: "shader",
    label: "shaders",
    desc: "shaderDesc",
    icon: Sparkles,
    color: "#cbb8ff",
  },
  {
    kind: "resourcepack",
    label: "textures",
    desc: "texDesc",
    icon: LayoutGrid,
    color: "#9dcafa",
  },
  {
    kind: "world",
    label: "worlds",
    desc: "mapDesc",
    icon: Map,
    color: "#f0ae9c",
  },
  {
    kind: "settings",
    label: "settings",
    desc: "settingDesc",
    icon: Settings2,
    color: "#bbbcc4",
  },
] as const;
const formatCount = (n: number) =>
  Intl.NumberFormat(undefined, {
    notation: "compact",
    maximumFractionDigits: 1,
  }).format(n);
function Brand() {
  return (
    <div className="brand">
      <div className="brand-icon">
        <Box size={23} strokeWidth={2} />
      </div>
      <div>
        Garita<span>Launcher</span>
        <small>ANGGO LABS</small>
      </div>
    </div>
  );
}
function IconButton({
  title,
  children,
  onClick,
  disabled = false,
}: {
  title: string;
  children: React.ReactNode;
  onClick: () => void;
  disabled?: boolean;
}) {
  return (
    <button
      className="icon-btn"
      title={title}
      aria-label={title}
      onClick={onClick}
      disabled={disabled}
    >
      {children}
    </button>
  );
}
function ProjectIcon({ project }: { project: Project }) {
  const [failed, setFailed] = useState(false);
  useEffect(() => setFailed(false), [project.icon]);
  return (
    <div className="project-icon">
      {project.icon && !failed ? (
        <img src={project.icon} alt="" onError={() => setFailed(true)} />
      ) : (
        <Blocks size={23} />
      )}
    </div>
  );
}
function accentStyle(value: string): CSSProperties {
  const accent = /^#[0-9a-f]{6}$/i.test(value) ? value : defaults.accent;
  const rgb = [1, 3, 5].map((index) =>
    parseInt(accent.slice(index, index + 2), 16),
  );
  const luminance = (color: number[]) =>
    color
      .map((component) => component / 255)
      .map((component) =>
        component <= 0.04045
          ? component / 12.92
          : ((component + 0.055) / 1.055) ** 2.4,
      )
      .reduce(
        (sum, component, index) =>
          sum + component * [0.2126, 0.7152, 0.0722][index],
        0,
      );
  let foreground = rgb;
  for (
    let blend = 0.1;
    luminance(foreground) < 0.32 && blend <= 1;
    blend += 0.1
  ) {
    foreground = rgb.map((component) =>
      Math.round(component + (255 - component) * blend),
    );
  }
  return {
    "--accent": accent,
    "--accent-ink": luminance(rgb) > 0.179 ? "#000000" : "#ffffff",
    "--accent-control-border":
      luminance(rgb) < 0.12 ? "var(--accent-text)" : "transparent",
    "--accent-text": `rgb(${foreground.join(",")})`,
  } as CSSProperties;
}
function App() {
  const [snapshot, setSnapshot] = useState<Snapshot>({
    profiles: [],
    settings: defaults,
    curseforgeConfigured: false,
    account: null,
    accountSelection: { mode: "premium", offline: null },
    online: false,
  });
  const [settings, setSettings] = useState(defaults);
  const [page, setPage] = useState<Page>("home");
  const [selected, setSelected] = useState("");
  const [manageTab, setManageTab] = useState<
    "mods" | "backups" | "logs" | "screenshots" | "packs"
  >("mods");
  const [manifest, setManifest] = useState<Manifest | null>(null);
  const [versionsLoading, setVersionsLoading] = useState(false);
  const [popular, setPopular] = useState<Project[]>([]);
  const [popularError, setPopularError] = useState("");
  const [popularLoading, setPopularLoading] = useState(true);
  const [comebackReport, setComebackReport] = useState<UpdateReport | null>(null);
  const popularRequest = useRef(0);
  const [busy, setBusy] = useState("");
  const [progress, setProgress] = useState<Progress | null>(null);
  const [notice, setNotice] = useState<{
    text: string;
    error?: boolean;
  } | null>(null);
  const [modal, setModal] = useState<"new" | "account" | null>(null);
  const [device, setDevice] = useState<{ code: string; url: string } | null>(
    null,
  );
  const [accountMode, setAccountMode] = useState<AccountMode>("premium");
  const [offlineName, setOfflineName] = useState("");
  const t = strings[settings.language] || strings.ca;
  const offlineSelected = snapshot.accountSelection.mode === "offline";
  const offlineNameValid = /^[a-zA-Z0-9_]{3,16}$/.test(offlineName.trim());
  const openAccount = () => {
    setAccountMode(snapshot.accountSelection.mode);
    setOfflineName(
      snapshot.accountSelection.offline?.name || snapshot.account?.name || "",
    );
    setModal("account");
  };
  const profile = snapshot.profiles.find((p) => p.id === selected);
  useEffect(() => setComebackReport(null), [selected]);
  const refresh = async () => {
    if (!native) return;
    const data = await api<Snapshot>("snapshot");
    setSnapshot(data);
    setSettings(data.settings);
    setSelected((id) =>
      data.profiles.some((p) => p.id === id) ? id : data.profiles[0]?.id || "",
    );
  };
  const loadVersions = async () => {
    if (!native || versionsLoading) return;
    setVersionsLoading(true);
    try {
      setManifest(await api<Manifest>("list_versions"));
    } catch (e) {
      setNotice({ text: t.versionError + " " + String(e), error: true });
    } finally {
      setVersionsLoading(false);
    }
  };
  const loadPopular = async () => {
    const request = ++popularRequest.current;
    setPopularError("");
    setPopularLoading(true);
    try {
      if (!native) {
        setPopularError(t.nativeOnly);
        return;
      }
      const projects = await api<Project[]>("recommendations", {
        id: profile?.id || null,
      });
      if (request === popularRequest.current) setPopular(projects);
    } catch (e) {
      if (request === popularRequest.current) {
        setPopular([]);
        setPopularError(String(e));
      }
    } finally {
      if (request === popularRequest.current) setPopularLoading(false);
    }
  };
  useEffect(() => {
    if (!native) return;
    refresh().catch((e) => setNotice({ text: String(e), error: true }));
    void loadVersions();
    let active = true;
    const clean: Promise<() => void>[] = [
      listen<Progress>("progress", (e) => active && setProgress(e.payload)),
      listen<{ code: string; url: string }>("device-code", (e) => {
        if (active) setDevice(e.payload);
      }),
    ];
    return () => {
      active = false;
      clean.forEach((p) => p.then((f) => f()));
    };
  }, []);
  useEffect(() => {
    if (!busy) void loadPopular();
  }, [selected, busy]);
  const run = async <T,>(
    label: string,
    action: () => Promise<T>,
    after?: (data: T) => void,
  ) => {
    if (!native) {
      setNotice({ text: t.nativeOnly, error: true });
      return;
    }
    if (busy) return;
    setBusy(label);
    setProgress(null);
    setNotice(null);
    try {
      const data = await action();
      after?.(data);
      await refresh();
      setNotice({ text: t.done });
    } catch (e) {
      setNotice({ text: String(e), error: true });
    } finally {
      setBusy("");
      setProgress(null);
    }
  };
  const selectProfile = (id: string) => {
    setSelected(id);
  };
  const withProfile = (action: (id: string) => void) =>
    profile
      ? action(profile.id)
      : setNotice({ text: t.noProfile, error: true });
  const folder = (name: string) =>
    withProfile(
      (id) =>
        void run(t.folder, () => api("open_folder", { id, folder: name })),
    );
  const importPack = async () => {
    if (!native) {
      setNotice({ text: t.nativeOnly, error: true });
      return;
    }
    const path = await open({
      multiple: false,
      filters: [{ name: "Modpack", extensions: ["mrpack", "zip"] }],
    });
    if (typeof path === "string")
      void run(
        t.import,
        () => api<Profile>("import_pack", { path }),
        (p) => {
          setSelected(p.id);
          setPage("manage");
        },
      );
  };
  const exportPack = async (format: "mrpack" | "zip" = "mrpack") => {
    if (!profile) return;
    const path = await save({
      defaultPath: profile.name + "." + format,
      filters: [{ name: format === "zip" ? "CurseForge" : "Modrinth", extensions: [format] }],
    });
    if (path)
      void run(t.export, () => api("export_pack", { id: profile.id, path }));
  };
  const saveAccount = () =>
    void run(
      t.save,
      () =>
        api<AccountSelection>("select_account", {
          mode: accountMode,
          name: accountMode === "offline" ? offlineName.trim() : null,
        }),
      () => {
        if (accountMode === "offline") setModal(null);
      },
    );
  const signIn = () => {
    if (!settings.microsoftClient) {
      setModal(null);
      setPage("settings");
      setNotice({ text: t.msDesc, error: true });
      return;
    }
    void run(
      t.signIn,
      async () => {
        setDevice(null);
        try {
          return await api<Account>("sign_in");
        } finally {
          setDevice(null);
        }
      },
      () => {
        if (accountMode === "premium") setModal(null);
      },
    );
  };
  const play = () => {
    if (!profile) {
      setModal("new");
      return;
    }
    if (!offlineSelected && !snapshot.online) {
      openAccount();
      return;
    }
    if (offlineSelected) {
      if (!snapshot.accountSelection.offline) {
        openAccount();
        return;
      }
      if (!profile.installed) {
        setNotice({ text: t.offlineInstallRequired, error: true });
        setManageTab("mods");
        setPage("manage");
        return;
      }
    }
    setModal(null);
    void run(
      t.play,
      () => api<number>("play", { id: profile.id }),
      (code) => {
        if (code !== 0) setPage("manage");
      },
    );
  };
  const changePage = (p: Page) => {
    setPage(p);
    setNotice(null);
  };
  const manage = (
    tab: "mods" | "backups" | "logs" | "screenshots" | "packs" = "mods",
  ) =>
    withProfile(() => {
      setManageTab(tab);
      changePage("manage");
    });
  return (
    <div className="app" style={accentStyle(settings.accent)}>
      <header className="titlebar" data-tauri-drag-region>
        <div data-tauri-drag-region className="title-brand">
          <Brand />
        </div>
        <div className="title-nav">
          <button
            onClick={() => changePage("home")}
            className={page === "home" ? "active" : ""}
          >
            <Gamepad2 size={16} />
            {t.home}
          </button>
          <button
            onClick={() => changePage("mod")}
            className={
              categories.some((c) => c.kind === page && page !== "settings")
                ? "active"
                : ""
            }
          >
            <Blocks size={16} />
            {t.explore}
          </button>
        </div>
        <div className="window-actions">
          <span className="version-pill">v{appPackage.version}</span>
          <IconButton
            title="Minimize"
            onClick={() => native && void getCurrentWindow().minimize()}
          >
            <Minus size={17} />
          </IconButton>
          <IconButton
            title="Maximize"
            onClick={() => native && void getCurrentWindow().toggleMaximize()}
          >
            <Square size={13} />
          </IconButton>
          <IconButton
            title={t.close}
            onClick={() => native && void getCurrentWindow().close()}
          >
            <X size={18} />
          </IconButton>
        </div>
      </header>
      <main>
        {!native && (
          <div className="banner">
            <CircleAlert size={16} />
            {t.nativeOnly}
          </div>
        )}
        {page === "home" && (
          <>
            <div className="welcome">
              <div>
                <h1>{t.welcome}</h1>
                <p>{t.welcomeDesc}</p>
              </div>
              <button
                className="subtle welcome-version"
                onClick={() => {
                  void loadVersions();
                  setModal("new");
                }}
              >
                <span className="version-icon">
                  <Box size={22} />
                </span>
                <div>
                  <small>{t.latest}</small>
                  <strong>{manifest?.latest.release || "Minecraft"}</strong>
                </div>
                <ChevronRight size={17} />
              </button>
            </div>
            <div className="dashboard">
              <section className="library panel">
                <div className="panel-title">
                  <div>
                    <h2>{t.installations}</h2>
                    <p>{t.downloaded}</p>
                  </div>
                  <IconButton
                    title={t.newInstall}
                    onClick={() => setModal("new")}
                  >
                    <Plus size={19} />
                  </IconButton>
                </div>
                <div className="library-list">
                  {snapshot.profiles.length === 0 ? (
                    <div className="empty-library">
                      <div className="empty-icon">
                        <HardDrive size={25} />
                      </div>
                      <h3>{t.empty}</h3>
                      <p>{t.emptyDesc}</p>
                      <button
                        className="primary small"
                        onClick={() => setModal("new")}
                      >
                        <Plus size={16} />
                        {t.newInstall}
                      </button>
                    </div>
                  ) : (
                    snapshot.profiles.map((p) => (
                      <button
                        key={p.id}
                        onClick={() => selectProfile(p.id)}
                        className={
                          "profile-row " + (p.id === selected ? "selected" : "")
                        }
                      >
                        <div
                          className={
                            "profile-block " +
                            (p.loader === "vanilla" ? "vanilla" : "modded")
                          }
                        >
                          <Box size={23} />
                        </div>
                        <div className="profile-label">
                          <strong>{p.name}</strong>
                          <small>
                            {p.version} · {p.loader}
                          </small>
                        </div>
                        {p.id === selected ? (
                          <Check size={17} />
                        ) : (
                          <span
                            className={
                              "status-dot " + (p.installed ? "valid" : "")
                            }
                          />
                        )}
                      </button>
                    ))
                  )}
                </div>
                {!!profile && (
                  <button className="library-manage" onClick={() => manage()}>
                    <Settings2 size={16} />
                    {t.manage}
                    <ChevronRight size={16} />
                  </button>
                )}
                <button
                  className="outline add-profile"
                  onClick={() => setModal("new")}
                >
                  <Plus size={17} />
                  {t.newInstall}
                </button>
              </section>
              <section className="explore panel">
                <div className="panel-title">
                  <div>
                    <h2>{t.explore}</h2>
                    <p>{t.exploreDesc}</p>
                  </div>
                </div>
                <div className="category-grid">
                  {categories.map((c) => (
                    <button
                      key={c.kind}
                      className="category"
                      onClick={() => changePage(c.kind)}
                      style={{ "--category": c.color } as CSSProperties}
                    >
                      <div className="category-icon">
                        <c.icon size={25} strokeWidth={1.7} />
                      </div>
                      <strong>{t[c.label]}</strong>
                      <span>{t[c.desc]}</span>
                      <ArrowUpRight size={15} className="cat-arrow" />
                    </button>
                  ))}
                </div>
              </section>
              <section className="popular panel">
                <div className="panel-title">
                  <div>
                    <h2>{t.popular}</h2>
                    <p>{t.popularDesc}</p>
                  </div>
                  <Sparkles className="muted" size={18} />
                </div>
                <div className="popular-list">
                  {popular.slice(0, 5).map((p) => (
                    <div className="popular-row" key={p.id}>
                      <ProjectIcon project={p} />
                      <div className="project-title">
                        <strong title={p.title}>{p.title}</strong>
                        <small>
                          {formatCount(p.downloads)} {t.downloads}
                        </small>
                      </div>
                      <IconButton
                        title={t.install}
                        onClick={() =>
                          withProfile(
                            (id) =>
                              void run(t.install, () =>
                                api("install_content", {
                                  id,
                                  project: p.id,
                                  kind: p.kind,
                                  source: p.source,
                                }),
                              ),
                          )
                        }
                        disabled={!!busy}
                      >
                        <ArrowDownToLine size={17} />
                      </IconButton>
                    </div>
                  ))}
                  {popular.length === 0 && (
                    <div className="catalog-empty">
                      <Blocks size={31} />
                      <p>
                        {popularError
                          ? t.unavailable
                          : popularLoading
                            ? t.loading
                            : t.noResults}
                      </p>
                      {popularError && (
                        <button className="text-button" onClick={loadPopular}>
                          <RefreshCw size={14} />
                          {t.retry}
                        </button>
                      )}
                    </div>
                  )}
                </div>
                <button
                  className="text-button view-all"
                  onClick={() => changePage("mod")}
                >
                  {t.viewAll}
                  <ArrowRight size={16} />
                </button>
              </section>
            </div>
            {profile?.lastPlayed &&
              Date.now() / 1000 - profile.lastPlayed > 30 * 86400 && (
                <>
                <div className="banner comeback">
                  <History size={19} />
                  <strong>{t.comeback}</strong>
                  <span>
                    {t.latest} · {manifest?.latest.release || profile.version}
                  </span>
                  <button
                    className="text-button"
                    disabled={!!busy}
                    onClick={() => void run(t.checkUpdates, () => api<UpdateReport>("check_mod_updates", { id: profile.id }), setComebackReport)}
                  >
                    {t.checkUpdates}
                  </button>
                </div>
                {comebackReport && <UpdateReportView report={comebackReport} t={t} />}
                </>
              )}
            <div className="quick-strip">
              <div className="quick-info">
                <span className="quick-icon">
                  <ShieldCheck size={22} />
                </span>
                <div>
                  <strong>SafeUpdate</strong>
                  <small>{t.compatibility}</small>
                </div>
              </div>
              <button
                className="outline"
                onClick={() =>
                  withProfile(
                    (id) =>
                      void run(t.safeUpdate, () => api("update_mods", { id })),
                  )
                }
                disabled={!!busy}
              >
                <RefreshCw size={15} />
                {t.safeUpdate}
              </button>
            </div>
          </>
        )}
        {page === "settings" && (
          <SettingsPage
            t={t}
            settings={settings}
            setSettings={setSettings}
            curseforgeConfigured={snapshot.curseforgeConfigured}
            run={run}
            busy={!!busy}
            onSave={(clearCurseforgeKey = false) =>
              void run(t.save, () =>
                api("save_settings", { settings, clearCurseforgeKey }),
              )
            }
            browseCurseForge={() =>
              void run(t.curseWebsite, () =>
                api("browse_curseforge", { kind: "mod", query: "" }),
              )
            }
            back={() => changePage("home")}
          />
        )}
        {page === "manage" && profile && (
          <ManagePage
            key={profile.id + "-" + manageTab}
            initialTab={manageTab}
            t={t}
            profile={profile}
            busy={!!busy}
            back={() => changePage("home")}
            run={run}
            folder={folder}
            exportPack={exportPack}
            onDuplicate={() =>
              void run(
                t.duplicate,
                () => api<Profile>("duplicate_profile", { id: profile.id }),
                (p) => setSelected(p.id),
              )
            }
          />
        )}
        {page !== "home" && page !== "settings" && page !== "manage" && (
          <Catalog
            key={page}
            kind={page}
            t={t}
            curseforgeConfigured={snapshot.curseforgeConfigured}
            profile={profile}
            busy={!!busy}
            back={() => changePage("home")}
            run={run}
            importPack={importPack}
            folder={folder}
            onPack={(p) => {
              setSelected(p.id);
              setPage("manage");
            }}
            selectNew={() => setModal("new")}
          />
        )}
      </main>
      {notice && (
        <div
          className={"toast " + (notice.error ? "error" : "")}
          role={notice.error ? "alert" : "status"}
        >
          {notice.error ? <CircleAlert size={19} /> : <Check size={19} />}
          <span>{notice.text}</span>
          <IconButton title={t.close} onClick={() => setNotice(null)}>
            <X size={16} />
          </IconButton>
        </div>
      )}
      {busy && (
        <div className="progress-tray" role="status" aria-live="polite">
          <LoaderCircle className="spin" size={19} />
          <div>
            <strong>{busy}</strong>
            <small>
              {progress?.phase || t.working}
              {progress && progress.total > 0
                ? " · " + progress.done + "/" + progress.total
                : ""}
            </small>
          </div>
          <div
            className={
              "progress-track " +
              (!progress || progress.total <= 0 ? "indeterminate" : "")
            }
            role="progressbar"
            aria-label={busy}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={
              progress && progress.total > 0
                ? Math.max(
                    0,
                    Math.min(
                      100,
                      Math.round((progress.done / progress.total) * 100),
                    ),
                  )
                : undefined
            }
          >
            <div
              style={{
                width:
                  progress && progress.total > 0
                    ? Math.max(
                        0,
                        Math.min(
                          100,
                          Math.round((progress.done / progress.total) * 100),
                        ),
                      ) + "%"
                    : "24%",
              }}
            />
          </div>
        </div>
      )}
      <footer className="bottom-bar">
        <button className="account-select" onClick={openAccount}>
          <span className="avatar">
            <UserRound size={20} />
          </span>
          <div>
            <small>
              {t.player} · {offlineSelected ? "Offline" : "Premium"}
            </small>
            <strong>
              {offlineSelected
                ? snapshot.accountSelection.offline?.name || t.local
                : snapshot.account?.name || t.signIn}
            </strong>
          </div>
          <ChevronDown size={16} />
        </button>
        <div className="bar-divider" />
        <div className="version-select">
          <Box size={22} />
          <div>
            <small>{t.version}</small>
            <Select
              label={t.version}
              value={selected}
              onChange={(value) =>
                value === "new" ? setModal("new") : selectProfile(value)
              }
              options={[
                ...snapshot.profiles.map((p) => ({
                  value: p.id,
                  label: `${p.name} · ${p.version}`,
                })),
                { value: "new", label: "+ " + t.newInstall },
              ]}
              placeholder={t.select}
              empty={t.noResults}
              searchLabel={t.searchOptions}
              compact
            />
          </div>
        </div>
        <div className="bottom-spacer" />
        <div className="utility">
          <IconButton title={t.backup} onClick={() => manage("backups")}>
            <DatabaseBackup size={21} />
          </IconButton>
          <IconButton title={t.crashDoctor} onClick={() => manage("logs")}>
            <History size={21} />
          </IconButton>
          <IconButton title={t.modsFolder} onClick={() => folder("mods")}>
            <FolderOpen size={22} />
          </IconButton>
        </div>
        <button
          className="play-button"
          onClick={() => play()}
          disabled={!!busy}
        >
          <Play size={22} fill="currentColor" />
          <span>{t.play}</span>
          <span className="play-arrow">
            <ArrowRight size={20} />
          </span>
        </button>
      </footer>
      {modal === "new" && (
        <NewProfile
          t={t}
          manifest={manifest}
          versionsLoading={versionsLoading}
          loadVersions={loadVersions}
          busy={!!busy}
          close={() => setModal(null)}
          submit={(name, version, loader, loaderVersion) =>
            void run(
              t.create,
              () =>
                api<Profile>("create_profile", {
                  name,
                  version,
                  loader,
                  loaderVersion,
                }),
              (p) => {
                setSelected(p.id);
                setModal(null);
                setPage("manage");
              },
            )
          }
        />
      )}
      {modal === "account" && (
        <Modal title={t.accountType} close={() => setModal(null)}>
          <div className="segmented" role="group" aria-label={t.accountType}>
            {(["premium", "offline"] as const).map((mode) => (
              <button
                key={mode}
                className={accountMode === mode ? "active full" : "full"}
                aria-pressed={accountMode === mode}
                disabled={!!busy}
                onClick={() => setAccountMode(mode)}
              >
                {mode === "premium" ? "Premium" : "Offline"}
              </button>
            ))}
          </div>
          <div className="account-card">
            <div className="big-avatar">
              <UserRound size={34} />
            </div>
            <h2>
              {accountMode === "offline"
                ? offlineName.trim() || t.localProfile
                : snapshot.account?.name || t.noAccount}
            </h2>
            <p>
              {accountMode === "offline"
                ? t.offlineReady
                : snapshot.online
                  ? t.statusOnline
                  : snapshot.account
                    ? t.statusOffline
                    : t.accountRequired}
            </p>
          </div>
          {device ? (
            <div className="device">
              <p>{t.device}</p>
              <strong>{device.code}</strong>
              <button className="outline" onClick={() => api("open_sign_in")}>
                <ExternalLink size={16} />
                {t.openBrowser}
              </button>
              <small>{t.deviceWaiting}</small>
            </div>
          ) : accountMode === "offline" ? (
            <form
              className="form"
              onSubmit={(event) => {
                event.preventDefault();
                saveAccount();
              }}
            >
              <label>
                {t.username}
                <input
                  value={offlineName}
                  onChange={(event) => setOfflineName(event.target.value)}
                  placeholder="Player"
                  minLength={3}
                  maxLength={16}
                  pattern="[a-zA-Z0-9_]{3,16}"
                  required
                  disabled={!!busy}
                />
                <small>{t.offlineNameHint}</small>
              </label>
              <button
                className="primary full"
                disabled={!!busy || !offlineNameValid}
              >
                <Check size={18} />
                {t.useOffline}
              </button>
              <small className="muted">{t.offlineInfo}</small>
            </form>
          ) : (
            <>
              {snapshot.accountSelection.mode !== "premium" ? (
                <button
                  className="primary full"
                  disabled={!!busy}
                  onClick={saveAccount}
                >
                  <Check size={18} />
                  {t.usePremium}
                </button>
              ) : !snapshot.online ? (
                <button
                  className="primary full"
                  disabled={!!busy}
                  onClick={signIn}
                >
                  <UserRound size={18} />
                  {t.signIn}
                </button>
              ) : (
                <button
                  className="primary full"
                  disabled={!!busy}
                  onClick={() => setModal(null)}
                >
                  <Check size={18} />
                  {t.ready}
                </button>
              )}
              {snapshot.account && (
                <div className="modal-actions">
                  <button
                    className="outline"
                    disabled={!!busy}
                    onClick={() =>
                      void run(
                        t.signOut,
                        () => api("sign_out"),
                        () => setModal(null),
                      )
                    }
                  >
                    {t.signOut}
                  </button>
                </div>
              )}
            </>
          )}
        </Modal>
      )}
    </div>
  );
}
function Modal({
  title,
  close,
  children,
}: {
  title: string;
  close: () => void;
  children: React.ReactNode;
}) {
  useEffect(() => {
    const handle = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
    };
    window.addEventListener("keydown", handle);
    return () => window.removeEventListener("keydown", handle);
  }, [close]);
  return (
    <div
      className="modal-overlay"
      onMouseDown={(e) => e.target === e.currentTarget && close()}
    >
      <section
        className="modal"
        role="dialog"
        aria-modal="true"
        aria-label={title}
      >
        <div className="modal-title">
          <h2>{title}</h2>
          <IconButton title="Close" onClick={close}>
            <X size={20} />
          </IconButton>
        </div>
        {children}
      </section>
    </div>
  );
}
function NewProfile({
  t,
  manifest,
  versionsLoading,
  loadVersions,
  busy,
  close,
  submit,
}: {
  t: Copy;
  manifest: Manifest | null;
  versionsLoading: boolean;
  loadVersions: () => void;
  busy: boolean;
  close: () => void;
  submit: (n: string, v: string, l: string, lv: string) => void;
}) {
  const [name, setName] = useState("");
  const [version, setVersion] = useState(manifest?.latest.release || "");
  const [loader, setLoader] = useState("vanilla");
  const [loaderVersion, setLoaderVersion] = useState("");
  const [loaders, setLoaders] = useState<string[]>([]);
  const [snap, setSnap] = useState(false);
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  useEffect(() => {
    if (!version && manifest) setVersion(manifest.latest.release);
  }, [manifest, version]);
  useEffect(() => {
    setLoaders([]);
    setLoaderVersion("");
    setError("");
    if (loader === "vanilla" || !version) {
      setLoading(false);
      return;
    }
    let active = true;
    setLoading(true);
    api<string[]>("list_loaders", { version, loader })
      .then((list) => {
        if (active) {
          setLoaders(list);
          setLoaderVersion(list[0] || "");
        }
      })
      .catch((e) => active && setError(String(e)))
      .finally(() => active && setLoading(false));
    return () => {
      active = false;
      setLoading(false);
    };
  }, [loader, version]);
  return (
    <Modal title={t.newInstall} close={close}>
      <form
        className="form"
        onSubmit={(e: FormEvent) => {
          e.preventDefault();
          if (
            !busy &&
            !loading &&
            name.trim() &&
            version &&
            (loader === "vanilla" || loaderVersion)
          ) {
            submit(name, version, loader, loaderVersion);
          }
        }}
      >
        <label>
          {t.name}
          <input
            autoFocus
            required
            value={name}
            onChange={(e) => setName(e.target.value)}
            placeholder={t.profileName}
          />
        </label>
        <label>
          {t.version}
          <Select
            label={t.version}
            value={version}
            onChange={setVersion}
            options={(manifest?.versions || [])
              .filter((v) => snap || v.type === "release")
              .map((v) => ({ value: v.id, label: v.id }))}
            placeholder={versionsLoading && !manifest ? t.loading : t.select}
            empty={t.noResults}
            searchLabel={t.searchOptions}
            searchable
            disabled={!manifest}
            loading={versionsLoading && !manifest}
          />
        </label>
        {!manifest && !versionsLoading && (
          <button type="button" className="text-button" onClick={loadVersions}>
            <RefreshCw size={15} />
            {t.retry}
          </button>
        )}
        <label className="check">
          <input
            type="checkbox"
            checked={snap}
            onChange={(e) => {
              setSnap(e.target.checked);
              if (
                !e.target.checked &&
                manifest?.versions.find((v) => v.id === version)?.type !==
                  "release"
              )
                setVersion(manifest?.latest.release || "");
            }}
          />
          {t.snapshots}
        </label>
        <label>
          {t.loader}
          <div className="loader-grid">
            {["vanilla", "fabric", "forge", "neoforge"].map((l) => (
              <button
                key={l}
                className={"outline " + (loader === l ? "chosen" : "")}
                type="button"
                onClick={() => setLoader(l)}
              >
                {l[0].toUpperCase() + l.slice(1)}
              </button>
            ))}
          </div>
        </label>
        {loader !== "vanilla" && (
          <label>
            {t.loaderVersion}
            <Select
              label={t.loaderVersion}
              value={loaderVersion}
              onChange={setLoaderVersion}
              options={loaders.map((version) => ({
                value: version,
                label: version,
              }))}
              placeholder={loading ? t.loading : t.noResults}
              empty={t.noResults}
              searchLabel={t.searchOptions}
              loading={loading}
              searchable
            />
          </label>
        )}
        {error && <p className="form-error">{error}</p>}
        <div className="modal-actions">
          <button type="button" className="outline" onClick={close}>
            {t.cancel}
          </button>
          <button
            className="primary"
            disabled={
              busy ||
              loading ||
              !name.trim() ||
              !version ||
              (loader !== "vanilla" && !loaderVersion)
            }
          >
            <Plus size={17} />
            {t.create}
          </button>
        </div>
      </form>
    </Modal>
  );
}
function PageHeading({
  title,
  description,
  back,
  children,
}: {
  title: string;
  description?: string;
  back: () => void;
  children?: React.ReactNode;
}) {
  return (
    <div className="page-heading">
      <button className="icon-btn back" onClick={back} aria-label="Back">
        <ArrowLeft size={22} />
      </button>
      <div>
        <h1>{title}</h1>
        {description && <p>{description}</p>}
      </div>
      <div className="heading-actions">{children}</div>
    </div>
  );
}
function SettingsPage({
  t,
  settings,
  setSettings,
  curseforgeConfigured,
  run,
  busy,
  onSave,
  browseCurseForge,
  back,
}: {
  t: Copy;
  settings: Settings;
  setSettings: (s: Settings) => void;
  curseforgeConfigured: boolean;
  run: Run;
  busy: boolean;
  onSave: (clearCurseforgeKey?: boolean) => void;
  browseCurseForge: () => void;
  back: () => void;
}) {
  const change = <K extends keyof Settings>(key: K, value: Settings[K]) =>
    setSettings({ ...settings, [key]: value });
  const [launcherRelease, setLauncherRelease] = useState<LauncherRelease | null | undefined>(undefined);
  const [downloadedUpdate, setDownloadedUpdate] = useState("");
  const getUpdate = async (name: string) => {
    const path = await save({ defaultPath: name });
    if (path) void run(t.downloadUpdate, () => api("download_launcher_update", { name, path }), () => setDownloadedUpdate(path));
  };
  return (
    <>
      <PageHeading title={t.settings} description={t.settingDesc} back={back}>
        <button className="primary" onClick={() => onSave()}>
          <Check size={17} />
          {t.save}
        </button>
      </PageHeading>
      <div className="settings-grid">
        <section className="panel form settings-panel">
          <h2>{t.general}</h2>
          <label>
            {t.language}
            <Select
              label={t.language}
              value={settings.language}
              onChange={(value) => change("language", value as Language)}
              options={[
                { value: "ca", label: "Català" },
                { value: "es", label: "Español" },
                { value: "en", label: "English" },
              ]}
              placeholder={t.language}
              empty={t.noResults}
              searchLabel={t.searchOptions}
            />
          </label>
          <label>
            {t.accent}
            <div className="colors">
              {[
                "#ffdf89",
                "#b4d7a8",
                "#a7c7ff",
                "#d7b6ff",
                "#f5a6bf",
                "#f5ac8b",
              ].map((c) => (
                <button
                  className={
                    "swatch " + (settings.accent === c ? "chosen" : "")
                  }
                  key={c}
                  style={{ background: c }}
                  aria-label={c}
                  onClick={() => change("accent", c)}
                >
                  {settings.accent === c && <Check size={20} />}
                </button>
              ))}
              <input
                type="color"
                value={settings.accent}
                aria-label={t.accent}
                onChange={(e) => change("accent", e.target.value)}
              />
            </div>
          </label>
          <label>
            {t.ram}
            <div className="range">
              <input
                type="range"
                min="1024"
                max="16384"
                step="512"
                value={settings.ram}
                onChange={(e) => change("ram", Number(e.target.value))}
              />
              <strong>{settings.ram / 1024} GB</strong>
            </div>
          </label>
          <label className="check">
            <input
              type="checkbox"
              checked={settings.autoBackup}
              onChange={(e) => change("autoBackup", e.target.checked)}
            />
            {t.autoBackup}
          </label>
          <label className="check">
            <input
              type="checkbox"
              checked={settings.autoUpdate}
              onChange={(e) => change("autoUpdate", e.target.checked)}
            />
            {t.autoUpdate}
          </label>
          <label>
            {t.java}
            <div className="input-row">
              <input
                value={settings.java}
                placeholder="Auto"
                onChange={(e) => change("java", e.target.value)}
              />
              <button
                className="outline"
                title={t.chooseJava}
                onClick={async () => {
                  if (native) {
                    const path = await open({ multiple: false });
                    if (typeof path === "string") change("java", path);
                  }
                }}
              >
                <FolderOpen size={18} />
              </button>
            </div>
            <small>{t.javaDesc}</small>
          </label>
        </section>
        <section className="panel form settings-panel">
          <h2>{t.account}</h2>
          <label>
            {t.msId}
            <input
              value={settings.microsoftClient}
              onChange={(e) => change("microsoftClient", e.target.value)}
              placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
            />
            <small>{t.msDesc}</small>
          </label>
          <h2>CurseForge</h2>
          <p className="muted settings-note">{t.curseDesc}</p>
          <button type="button" className="outline" onClick={browseCurseForge}>
            <ExternalLink size={16} />
            {t.curseWebsite}
          </button>
          <details className="advanced-settings">
            <summary>{t.curseAdvanced}</summary>
            {curseforgeConfigured && (
              <p className="muted settings-note">{t.curseConfigured}</p>
            )}
            <label>
              {t.curseKey}
              <input
                type="password"
                autoComplete="new-password"
                value={settings.curseforgeKey}
                placeholder={curseforgeConfigured ? t.curseReplaceKey : ""}
                onChange={(e) => change("curseforgeKey", e.target.value)}
              />
            </label>
            {curseforgeConfigured && (
              <button
                type="button"
                className="outline"
                onClick={() => onSave(true)}
              >
                {t.curseClearKey}
              </button>
            )}
          </details>
          <div className="about">
            <Brand />
            <p>{appPackage.version} · Anggo Labs · MIT</p>
            <p>Minecraft Java Edition</p>
          </div>
          <h2>{t.launcherUpdates}</h2>
          <button type="button" className="outline" disabled={busy} onClick={() => void run(t.checkUpdates, () => api<LauncherRelease | null>("check_launcher_update"), setLauncherRelease)}>
            <RefreshCw size={16} /> {t.checkUpdates}
          </button>
          {launcherRelease !== undefined && (
            <div className="settings-note">
              {launcherRelease ? (launcherRelease.available ? `${t.newVersion} ${launcherRelease.latest}` : t.upToDate) : t.noRelease}
              {launcherRelease?.available && launcherRelease.assets.map((asset) => (
                <button className="outline small" key={asset.name} disabled={busy} onClick={() => void getUpdate(asset.name)}>
                  <ArrowDownToLine size={15} /> {asset.name}
                </button>
              ))}
              {downloadedUpdate && <p>{t.updateSaved} {downloadedUpdate}</p>}
            </div>
          )}
          <button type="button" className="outline" disabled={busy} onClick={() => void run(t.releases, () => api("open_launcher_releases"))}>
            <ExternalLink size={16} /> {t.releases}
          </button>
        </section>
      </div>
    </>
  );
}
type Run = (
  label: string,
  action: () => Promise<any>,
  after?: (data: any) => void,
) => Promise<void>;
function UpdateReportView({ report, t }: { report: UpdateReport; t: Copy }) {
  return <div className="panel manage-panel">
    <strong>{report.available.length} {t.updatesAvailable}</strong>
    {report.available.length > 0 && <p>{report.available.join(" · ")}</p>}
    {report.unavailable.length > 0 && <details><summary>{report.unavailable.length} {t.updateUnavailable}</summary>{report.unavailable.map((message) => <p key={message}>{message}</p>)}</details>}
  </div>;
}
function Catalog({
  kind,
  t,
  curseforgeConfigured,
  profile,
  busy,
  back,
  run,
  importPack,
  folder,
  onPack,
  selectNew,
}: {
  kind: Kind;
  t: Copy;
  curseforgeConfigured: boolean;
  profile?: Profile;
  busy: boolean;
  back: () => void;
  run: Run;
  importPack: () => void;
  folder: (name: string) => void;
  onPack: (p: Profile) => void;
  selectNew: () => void;
}) {
  const [query, setQuery] = useState("");
  const [source, setSource] = useState("modrinth");
  const [filter, setFilter] = useState(true);
  const [items, setItems] = useState<Project[]>([]);
  const [hasMore, setHasMore] = useState(false);
  const [filterRelaxed, setFilterRelaxed] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState("");
  const [offset, setOffset] = useState(0);
  const [reload, setReload] = useState(0);
  const category = categories.find((c) => c.kind === kind)!;
  const indexed = source === "curseforge" && !curseforgeConfigured && kind !== "world";
  const manual = source === "curseforge" && !curseforgeConfigured && kind === "world";
  const needsModLoader = kind === "mod" && profile?.loader === "vanilla";
  const browse = () =>
    void run(t.curseWebsite, () => api("browse_curseforge", { kind, query }));
  const importFile = async () => {
    if (kind === "modpack") {
      importPack();
      return;
    }
    if (!profile || !native) return;
    try {
      const file = await open({
        multiple: false,
        filters: [
          {
            name: t[category.label],
            extensions: [kind === "mod" ? "jar" : "zip"],
          },
        ],
      });
      if (typeof file === "string")
        await run(t.importLocal, () =>
          api("import_local_content", { id: profile.id, kind, path: file }),
        );
    } catch (error) {
      await run(t.importLocal, async () => {
        throw error;
      });
    }
  };
  const importFolder = async () => {
    if (!profile || !native) return;
    try {
      const path = await open({ directory: true, multiple: false });
      if (typeof path === "string")
        await run(
          t.importInstance,
          () => api<Profile>("import_local_instance", { id: profile.id, path }),
          onPack,
        );
    } catch (error) {
      await run(t.importInstance, async () => {
        throw error;
      });
    }
  };
  useEffect(() => {
    if (manual) {
      setItems([]);
      setHasMore(false);
      setFilterRelaxed(false);
      setLoading(false);
      setError("");
      return;
    }
    setLoading(true);
    setError("");
    let alive = true;
    const timer = setTimeout(() => {
      setLoading(true);
      setError("");
      if (!native) {
        setLoading(false);
        setError(t.nativeOnly);
        return;
      }
      api<{ items: Project[]; hasMore: boolean; filterRelaxed: boolean }>("search_catalog", {
        query,
        kind,
        source,
        id: filter ? profile?.id || null : null,
        offset,
      })
        .then((results) => {
          if (alive) {
            setItems(results.items);
            setHasMore(results.hasMore);
            setFilterRelaxed(results.filterRelaxed);
          }
        })
        .catch((e) => {
          if (alive) {
            setError(String(e));
            setItems([]);
            setHasMore(false);
            setFilterRelaxed(false);
          }
        })
        .finally(() => alive && setLoading(false));
    }, indexed ? 450 : 220);
    return () => {
      alive = false;
      clearTimeout(timer);
    };
  }, [query, kind, source, filter, profile?.id, offset, reload, manual, indexed]);
  return (
    <>
      <PageHeading
        title={t[category.label]}
        description={t[category.desc]}
        back={back}
      >
        {profile && (
          <button
            className="outline"
            onClick={() =>
              folder(
                {
                  mod: "mods",
                  modpack: "",
                  shader: "shaderpacks",
                  resourcepack: "resourcepacks",
                  world: "saves",
                }[kind],
              )
            }
          >
            <FolderOpen size={17} />
            {t.folder}
          </button>
        )}
        {kind === "modpack" && (
          <button className="primary" onClick={importPack}>
            <ArrowDownToLine size={17} />
            {t.import}
          </button>
        )}
      </PageHeading>
      <div className="catalog-controls">
        <div className="search">
          <Search size={20} />
          <input
            aria-label={t.search}
            placeholder={t.search}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setOffset(0);
            }}
          />
        </div>
        <div className="segmented">
          {["modrinth", "curseforge"].map((s) => (
            <button
              className={source === s ? "active" : ""}
              key={s}
              onClick={() => {
                setSource(s);
                setOffset(0);
              }}
            >
              {s === "modrinth" ? "Modrinth" : "CurseForge"}
            </button>
          ))}
        </div>
        {!manual && (
          <label className="check">
            <input
              type="checkbox"
              checked={filter}
              onChange={(e) => {
                setFilter(e.target.checked);
                setOffset(0);
              }}
            />
            {t.filter}
          </label>
        )}
      </div>
      {source === "curseforge" && (
        <section className="panel manual-catalog">
          <div
            className="category-icon"
            style={{ "--category": "var(--accent-text)" } as CSSProperties}
          >
            <ExternalLink size={21} />
          </div>
          <div className="manual-content">
            <h2>{indexed ? (kind === "mod" || kind === "modpack" ? "CurseForge · ModDex" : "CurseForge · Modpack Index") : manual ? t.curseManualTitle : "CurseForge"}</h2>
            {indexed && <p>{t.curseMcimDesc}</p>}
            {!indexed && <p>{kind === "modpack" ? t.curseManualPack : t.curseManualDesc}</p>}
            {profile && (
              <small>
                {t.version}: {profile.version} · {profile.loader}
              </small>
            )}
          </div>
          <div className="manual-actions">
            <button
              type="button"
              className="primary"
              disabled={busy}
              onClick={browse}
            >
              <ExternalLink size={16} />
              {t.curseWebsite}
            </button>
            {kind === "modpack" ? (
              <>
                <button
                  type="button"
                  className="outline"
                  disabled={busy || !profile}
                  onClick={importFolder}
                >
                  <FolderOpen size={16} />
                  {t.importInstance}
                </button>
                {!profile && (
                  <button className="text-button" onClick={selectNew}>
                    {t.newInstall}
                  </button>
                )}
              </>
            ) : (
              <button
                type="button"
                className="outline"
                disabled={busy || !profile || needsModLoader}
                title={needsModLoader ? t.modLoaderRequired : undefined}
                onClick={importFile}
              >
                <ArrowDownToLine size={16} />
                {t.importLocal}
              </button>
            )}
          </div>
        </section>
      )}
      {kind === "modpack" && (
        <div className="banner">
          <BookOpen size={18} />
          {t.packHint}
        </div>
      )}
      {!profile && kind !== "modpack" && (
        <div className="banner">
          <CircleAlert size={18} />
          {t.noProfile}
          <button className="text-button" onClick={selectNew}>
            {t.newInstall}
          </button>
        </div>
      )}
      {needsModLoader && (
        <div className="banner">
          <CircleAlert size={18} />
          {t.modLoaderRequired}
        </div>
      )}
      {!loading && filterRelaxed && (
        <div className="banner">
          <CircleAlert size={18} />
          {t.curseFilterRelaxed}
        </div>
      )}
      {manual ? null : loading ? (
        <div
          className="center-state loading-state"
          role="status"
          aria-live="polite"
        >
          <LoaderCircle className="spin" size={28} />
          {t.loading}
        </div>
      ) : error ? (
        <div className="center-state error-state" role="alert">
          <CircleAlert size={30} />
          <strong>{t.unavailable}</strong>
          <p>{error}</p>
          <button className="outline" onClick={() => setReload((r) => r + 1)}>
            <RefreshCw size={16} />
            {t.retry}
          </button>
        </div>
      ) : items.length === 0 ? (
        <div className="center-state">
          <Search size={30} />
          {t.noResults}
        </div>
      ) : (
        <div className="cards">
          {items.map((p) => (
            <article className="project-card panel" key={p.id}>
              <div className="card-leading">
                <ProjectIcon project={p} />
                <div>
                  <h3>{p.title}</h3>
                  <small>
                    {p.author && `${p.author} · `}{formatCount(p.downloads)} {t.downloads}
                    {p.source === "curseforge-mcim" && " · MCIM"}
                    {p.source === "curseforge-index" && " · Modpack Index"}
                    {p.source === "curseforge-moddex" && " · ModDex"}
                  </small>
                </div>
              </div>
              <p>{p.description}</p>
              <div className="card-actions">
                {(p.source === "curseforge-index" || p.source === "curseforge-mcim" || p.source === "curseforge-moddex") && !p.installId ? (
                  <button
                    className="primary small"
                    disabled={busy}
                    onClick={() =>
                      void run(t.curseWebsite, () =>
                        api("open_project", {
                          source: p.source,
                          id: p.id,
                          kind: p.kind,
                        }),
                      )
                    }
                  >
                    <ExternalLink size={16} /> {t.curseWebsite}
                  </button>
                ) : (
                  <>
                    <button
                      className="icon-btn"
                      title={t.openProject}
                      aria-label={t.openProject}
                      onClick={() => void run(t.openProject, () =>
                        p.installId && profile && p.kind === "mod"
                          ? api("browse_compatible_curseforge", { id: profile.id, project: p.installId, slug: p.id })
                          : api("open_project", { source: p.source, id: p.id, kind: p.kind }),
                      )}
                    >
                      <ExternalLink size={17} />
                    </button>
                    <button
                      className="primary small"
                      disabled={
                        busy || needsModLoader || (!profile && kind !== "modpack")
                      }
                      title={needsModLoader ? t.modLoaderRequired : undefined}
                      onClick={() =>
                        kind === "modpack"
                          ? void run(
                              t.install,
                              () =>
                                api<Profile>("download_pack", {
                                  project: p.installId ?? p.id,
                                  source: p.installId ? "curseforge" : p.source,
                                }),
                              onPack,
                            )
                          : profile &&
                            void run(t.install, () =>
                              api("install_content", {
                                id: profile.id,
                                project: p.installId ?? p.id,
                                kind: p.kind,
                                source: p.installId ? "curseforge" : p.source,
                              }),
                            )
                      }
                    >
                      <ArrowDownToLine size={16} /> {t.install}
                    </button>
                  </>
                )}
              </div>
            </article>
          ))}
        </div>
      )}
      {!manual && (
        <div className="pagination">
          {offset > 0 && (
            <button
              className="outline"
              onClick={() => setOffset((o) => Math.max(0, o - 24))}
            >
              <ArrowLeft size={16} />
            </button>
          )}
          {!loading && hasMore && (
            <button
              className="outline"
              onClick={() => setOffset((o) => o + 24)}
            >
              {t.next}
              <ArrowRight size={16} />
            </button>
          )}
        </div>
      )}
    </>
  );
}
function ManagePage({
  initialTab,
  t,
  profile,
  busy,
  back,
  run,
  folder,
  exportPack,
  onDuplicate,
}: {
  initialTab: "mods" | "backups" | "logs" | "screenshots" | "packs";
  t: Copy;
  profile: Profile;
  busy: boolean;
  back: () => void;
  run: Run;
  folder: (f: string) => void;
  exportPack: (format?: "mrpack" | "zip") => void;
  onDuplicate: () => void;
}) {
  const [tab, setTab] = useState<
    "mods" | "backups" | "logs" | "screenshots" | "packs"
  >(initialTab);
  const [files, setFiles] = useState<string[]>([]);
  const [worldBackups, setWorldBackups] = useState<string[]>([]);
  const [modBackups, setModBackups] = useState<string[]>([]);
  const [logs, setLogs] = useState<{ text: string; findings: string[] }>({
    text: "",
    findings: [],
  });
  const [err, setErr] = useState("");
  const [collectionList, setCollectionList] = useState<
    { id: string; name: string; projects: unknown[] }[]
  >([]);
  const [collectionName, setCollectionName] = useState("");
  const [audit, setAudit] = useState<{ findings: string[]; unknown: number }>({ findings: [], unknown: 0 });
  const [updateReport, setUpdateReport] = useState<UpdateReport | null>(null);
  const fetchData = async () => {
    if (!native) return;
    try {
      const id = profile.id;
      if (tab === "mods" || tab === "screenshots")
        setFiles(await api<string[]>("list_files", { id, folder: tab }));
      if (tab === "mods") setAudit(await api("audit_mods", { id }));
      if (tab === "backups") {
        setWorldBackups(
          await api<string[]>("backups", { id, folder: "saves" }),
        );
        setModBackups(await api<string[]>("backups", { id, folder: "mods" }));
      }
      if (tab === "logs") setLogs(await api("log", { id }));
      if (tab === "packs") setCollectionList(await api("collections"));
    } catch (e) {
      setErr(String(e));
    }
  };
  useEffect(() => {
    setErr("");
    setFiles([]);
    void fetchData();
  }, [tab, profile.id, busy]);
  useEffect(() => setUpdateReport(null), [profile.id]);
  const action = (
    label: string,
    command: string,
    args: Record<string, unknown> = {},
  ) => {
    setUpdateReport(null);
    void run(label, () => api(command, { id: profile.id, ...args }));
  };
  const importMod = async () => {
    const path = await open({ multiple: false, filters: [{ name: "Minecraft mod", extensions: ["jar"] }] });
    if (typeof path === "string") action(t.importLocal, "import_local_content", { kind: "mod", path });
  };
  return (
    <>
      <PageHeading
        title={profile.name}
        description={t.manageDescription}
        back={back}
      >
        <button
          className="outline"
          disabled={busy}
          onClick={() => {
            const name = prompt(t.name, profile.name);
            if (name?.trim()) action(t.save, "rename_profile", { name });
          }}
        >
          {t.rename}
        </button>
        <button className="outline" disabled={busy} onClick={onDuplicate}>
          <CopyIcon size={16} />
          {t.duplicate}
        </button>
        <button
          className="primary"
          disabled={busy}
          onClick={() => action(t.download, "install_profile")}
        >
          <ArrowDownToLine size={17} />
          {t.download}
        </button>
      </PageHeading>
      <div className="profile-hero panel">
        <span className="profile-block large">
          <Box size={35} />
        </span>
        <div>
          <h2>
            {profile.version} · {profile.loader}
          </h2>
          <p>{profile.installed ? t.installed : t.pending}</p>
        </div>
        <div className="profile-stat">
          <Clock3 size={20} />
          <div>
            <small>{t.stats}</small>
            <strong>
              {Math.floor(profile.playSeconds / 3600)} {t.hours}{" "}
              {Math.floor((profile.playSeconds % 3600) / 60)} {t.minutes}
            </strong>
          </div>
        </div>
        <button className="outline" onClick={() => folder("")}>
          <FolderOpen size={17} />
          {t.folder}
        </button>
      </div>
      {profile.lastPlayed && (
        <div className="banner">
          <History size={18} />
          {t.lastPlayed}:{" "}
          {new Date(profile.lastPlayed * 1000).toLocaleDateString()}{" "}
        </div>
      )}
      <div className="tabs">
        {(
          [
            ["mods", t.mods, Blocks],
            ["backups", t.backup, DatabaseBackup],
            ["logs", t.crashDoctor, History],
            ["screenshots", t.gallery, ImageIcon],
            ["packs", t.collection, Layers3],
          ] as const
        ).map(([id, label, Icon]) => (
          <button
            className={tab === id ? "active" : ""}
            key={id}
            onClick={() => setTab(id)}
          >
            <Icon size={18} />
            {label}
          </button>
        ))}
      </div>
      <section className="panel manage-panel">
        {err && <p className="form-error">{err}</p>}
        {tab === "mods" && (
          <>
            <div className="section-actions">
              <h2>{t.mods}</h2>
              <button
                className="outline"
                disabled={busy}
                onClick={() => action(t.safeUpdate, "update_mods")}
              >
                <RefreshCw size={16} />
                {t.safeUpdate}
              </button>
              <button className="outline" disabled={busy} onClick={() => void run(t.checkUpdates, () => api<UpdateReport>("check_mod_updates", { id: profile.id }), setUpdateReport)}>
                <Search size={16} /> {t.checkUpdates}
              </button>
              <button className="outline" disabled={busy || profile.loader === "vanilla"} onClick={() => void importMod()}>
                <Plus size={16} /> {t.importLocal}
              </button>
              <button className="outline" onClick={() => folder("mods")}>
                <FolderOpen size={16} />
                {t.modsFolder}
              </button>
            </div>
            <p className="muted">{t.compatibility}</p>
            {profile.loader === "forge" && <div className="banner"><span>{t.optifineHint}</span><button className="text-button" onClick={() => void run("OptiFine", () => api("open_optifine"))}>OptiFine <ExternalLink size={15} /></button></div>}
            {updateReport && <UpdateReportView report={updateReport} t={t} />}
            {audit.unknown > 0 && <div className="banner"><CircleAlert size={17} />{audit.unknown} {t.unknownMods}</div>}
            {audit.findings.map((finding) => <div className="banner" key={finding}><CircleAlert size={17} />{finding}</div>)}
            {files.length === 0 ? (
              <div className="center-state compact">
                <Blocks size={25} />
                {t.noFiles}
              </div>
            ) : (
              files.map((f) => (
                <div className="file-row" key={f}>
                  <Blocks size={17} />
                  <span>{f}</span>
                  {/\.jar(\.disabled)?$/.test(f) && (
                    <>
                    <button
                      aria-label={f}
                      className={
                        "switch " + (!f.endsWith(".disabled") ? "on" : "")
                      }
                      disabled={busy}
                      onClick={() => action(t.mods, "toggle_mod", { name: f })}
                    >
                      <span />
                    </button>
                    <button className="icon-btn" disabled={busy} title={t.removeMod} aria-label={`${t.removeMod} ${f}`} onClick={() => { if (confirm(t.removeModConfirm)) action(t.removeMod, "remove_mod", { name: f }); }}><Trash2 size={16} /></button>
                    </>
                  )}
                </div>
              ))
            )}
          </>
        )}
        {tab === "backups" &&
          (["saves", "mods"] as const).map((kind) => (
            <div className="backup-group" key={kind}>
              <div className="section-actions">
                <h2>{kind === "saves" ? t.saves : t.mods}</h2>
                <button
                  className="outline"
                  disabled={busy}
                  onClick={() =>
                    action(t.createBackup, "backup", { folder: kind })
                  }
                >
                  <Plus size={17} />
                  {t.createBackup}
                </button>
              </div>
              {(kind === "saves" ? worldBackups : modBackups).map((name) => (
                <div className="file-row" key={name}>
                  <DatabaseBackup size={17} />
                  <span>{name}</span>
                  <button
                    className="outline small"
                    disabled={busy}
                    onClick={() => {
                      if (confirm(t.restoreConfirm))
                        action(t.restore, "restore", { folder: kind, name });
                    }}
                  >
                    {t.restore}
                  </button>
                </div>
              ))}
            </div>
          ))}
        {tab === "logs" && (
          <>
            <div className="section-actions">
              <h2>{t.crashDoctor}</h2>
              <button className="outline" onClick={fetchData}>
                <RefreshCw size={16} />
                {t.retry}
              </button>
            </div>
            {logs.findings.map((f) => (
              <div className="banner" key={f}>
                <CircleAlert size={17} />
                {f}
              </div>
            ))}
            <pre className="log">{logs.text || t.noLog}</pre>
          </>
        )}
        {tab === "screenshots" && (
          <>
            <div className="section-actions">
              <h2>{t.gallery}</h2>
              <button className="outline" onClick={() => folder("screenshots")}>
                <FolderOpen size={16} />
                {t.folder}
              </button>
            </div>
            {files.length === 0 ? (
              <div className="center-state compact">
                <ImageIcon size={28} />
                {t.noFiles}
              </div>
            ) : (
              <div className="gallery-grid">
                {files.map((f) => (
                  <Screenshot
                    key={f}
                    id={profile.id}
                    name={f}
                    onOpen={() =>
                      action(t.gallery, "open_screenshot", { name: f })
                    }
                  />
                ))}
              </div>
            )}
          </>
        )}
        {tab === "packs" && (
          <>
            <h2>{t.collection}</h2>
            <p className="muted">{t.collectionDesc}</p>
            <div className="collection-controls">
              <input
                aria-label={t.collectionName}
                value={collectionName}
                onChange={(e) => setCollectionName(e.target.value)}
                placeholder={t.collectionName}
              />
              <button
                className="primary"
                disabled={busy || !collectionName.trim()}
                onClick={() =>
                  void run(
                    t.saveCollection,
                    () =>
                      api("save_collection", {
                        id: profile.id,
                        name: collectionName,
                      }),
                    () => setCollectionName(""),
                  )
                }
              >
                <Plus size={17} />
                {t.saveCollection}
              </button>
              <button className="outline" onClick={() => exportPack("mrpack")}>
                <ArrowDownToLine size={18} />
                {t.export}
              </button>
              <button className="outline" onClick={() => exportPack("zip")}><ArrowDownToLine size={18} /> {t.exportCurseForge}</button>
            </div>
            {collectionList.map((c) => (
              <div className="file-row" key={c.id}>
                <Layers3 size={19} />
                <span>
                  <strong>{c.name}</strong> · {c.projects.length} {t.mods}
                </span>
                <button
                  className="outline"
                  disabled={busy}
                  onClick={() =>
                    action(t.install, "apply_collection", {
                      collectionId: c.id,
                    })
                  }
                >
                  <ArrowDownToLine size={16} />
                  {t.install}
                </button>
                <button className="icon-btn" title={t.rename} aria-label={`${t.rename} ${c.name}`} disabled={busy} onClick={() => { const name = prompt(t.collectionName, c.name); if (name?.trim()) action(t.rename, "rename_collection", { collectionId: c.id, name }); }}><Settings2 size={16} /></button>
                <button className="icon-btn" title={t.replaceCollection} aria-label={`${t.replaceCollection} ${c.name}`} disabled={busy} onClick={() => { if (confirm(t.replaceCollectionConfirm)) action(t.replaceCollection, "save_collection", { collectionId: c.id, name: c.name }); }}><RefreshCw size={16} /></button>
                <button className="icon-btn" title={t.deleteCollection} aria-label={`${t.deleteCollection} ${c.name}`} disabled={busy} onClick={() => { if (confirm(t.deleteCollectionConfirm)) action(t.deleteCollection, "delete_collection", { collectionId: c.id }); }}><Trash2 size={16} /></button>
              </div>
            ))}
          </>
        )}
      </section>
    </>
  );
}
function Screenshot({
  id,
  name,
  onOpen,
}: {
  id: string;
  name: string;
  onOpen: () => void;
}) {
  const [image, setImage] = useState("");
  useEffect(() => {
    let active = true;
    api<string>("screenshot_preview", { id, name })
      .then((url) => active && setImage(url))
      .catch(() => {});
    return () => {
      active = false;
    };
  }, [id, name]);
  return (
    <button className="screenshot" onClick={onOpen}>
      {image ? (
        <img src={image} alt={name} />
      ) : (
        <div>
          <ImageIcon size={32} />
        </div>
      )}
      <span>
        {name}
        <ExternalLink size={13} />
      </span>
    </button>
  );
}
createRoot(document.getElementById("root")!).render(<App />);
