import React, { useEffect, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Check,
  Info,
  Keyboard,
  LayoutGrid,
  Mic,
  Monitor,
  Moon,
  Music,
  Palette,
  Sliders,
  Sun,
  Volume2,
} from "lucide-react";
import { getText } from "../i18n";
import type {
  AppConfig,
  FlyoutPosition,
  FullscreenMode,
  MicHotkeyPreset,
  SystemTheme,
  ThemeMode,
} from "../types";
import { AboutPage } from "./AboutPage";
import { MoeFlyoutIcon, MoeFlyoutWordmark } from "./BrandLogos";

type NavTab = "general" | "placement" | "features" | "about";

interface UiNavRequest {
  tab: string;
  checkUpdate: boolean;
}

function parseInitialNav(): {
  tab: NavTab;
  checkUpdate: boolean;
  justUpdated: boolean;
} {
  const hash = window.location.hash || "";
  const qIdx = hash.indexOf("?");
  if (qIdx === -1)
    return { tab: "general", checkUpdate: false, justUpdated: false };
  const params = new URLSearchParams(hash.slice(qIdx + 1));
  const rawTab = params.get("tab");
  const tab: NavTab =
    rawTab === "placement" || rawTab === "features" || rawTab === "about"
      ? rawTab
      : "general";
  return {
    tab,
    checkUpdate: params.get("check") === "1",
    justUpdated: params.get("updated") === "1",
  };
}

const POSITIONS: FlyoutPosition[] = [
  "top-left",
  "top-center",
  "top-right",
  "bottom-left",
  "bottom-center",
  "bottom-right",
];

interface ToggleProps {
  checked: boolean;
  onChange: (next: boolean) => void;
}

const FluentToggle: React.FC<ToggleProps> = ({ checked, onChange }) => (
  <button
    type="button"
    role="switch"
    aria-checked={checked}
    onClick={() => onChange(!checked)}
    className={`relative inline-flex h-[22px] w-[42px] shrink-0 items-center rounded-full transition-colors cursor-pointer ${
      checked ? "bg-[#2563EB]" : "bg-slate-300 dark:bg-slate-700"
    }`}
  >
    <span
      className="inline-block h-[16px] w-[16px] rounded-full bg-white shadow transition-transform duration-150"
      style={{
        transform: checked ? "translateX(23px)" : "translateX(3px)",
      }}
    />
  </button>
);

export const SettingsView: React.FC = () => {
  const initialNav = parseInitialNav();
  const [config, setConfig] = useState<AppConfig | null>(null);
  const [sysTheme, setSysTheme] = useState<SystemTheme>({
    isDark: false,
    accentColor: "#2563eb",
  });
  const [activeTab, setActiveTab] = useState<NavTab>(initialNav.tab);
  const [autoCheckToken, setAutoCheckToken] = useState<number>(
    initialNav.checkUpdate ? 1 : 0,
  );
  const [savedNotice, setSavedNotice] = useState(false);
  const [errorToast, setErrorToast] = useState<string | null>(null);

  const loadInitial = async () => {
    const [cfg, th] = await Promise.all([
      invoke<AppConfig>("get_config"),
      invoke<SystemTheme>("get_system_theme"),
    ]);
    setConfig(cfg);
    setSysTheme(th);
  };

  useEffect(() => {
    void loadInitial();
    const unlistenRefresh = listen("settings:refresh", () => {
      void loadInitial();
    });
    const unlistenCfg = listen<AppConfig>("config:updated", (e) => {
      setConfig(e.payload);
    });
    const onFocus = () => {
      invoke<UiNavRequest | null>("consume_ui_nav")
        .then((nav) => {
          if (!nav) return;
          if (
            nav.tab === "general" ||
            nav.tab === "placement" ||
            nav.tab === "features" ||
            nav.tab === "about"
          ) {
            setActiveTab(nav.tab);
          }
          if (nav.checkUpdate) {
            setAutoCheckToken((n) => n + 1);
          }
        })
        .catch(() => {});
    };
    window.addEventListener("focus", onFocus);
    return () => {
      unlistenRefresh.then((fn) => fn());
      unlistenCfg.then((fn) => fn());
      window.removeEventListener("focus", onFocus);
    };
  }, []);

  const isDark = config
    ? config.theme === "dark" || (config.theme === "system" && sysTheme.isDark)
    : sysTheme.isDark;

  useEffect(() => {
    document.documentElement.classList.toggle("dark", isDark);
  }, [isDark]);

  if (!config) {
    return (
      <div className="flex h-screen w-screen items-center justify-center bg-[#F4F7FC] text-slate-500 text-xs dark:bg-slate-950 dark:text-slate-400">
        Loading...
      </div>
    );
  }

  const t = getText(config.language);

  const updateConfig = async (patch: Partial<AppConfig>) => {
    const prev = config;
    const next = { ...config, ...patch };
    setConfig(next);
    setErrorToast(null);
    try {
      const saved = await invoke<AppConfig>("save_config", { newConfig: next });
      setConfig(saved);
      setSavedNotice(true);
      setTimeout(() => setSavedNotice(false), 1400);
    } catch (err) {
      setConfig(prev);
      setErrorToast(String(err));
      setTimeout(() => setErrorToast(null), 4000);
    }
  };

  const navItems: { id: NavTab; label: string; icon: React.ReactNode }[] = [
    { id: "general", label: t.navGeneral, icon: <Palette className="h-4 w-4" /> },
    { id: "placement", label: t.navPlacement, icon: <LayoutGrid className="h-4 w-4" /> },
    { id: "features", label: t.navFeatures, icon: <Sliders className="h-4 w-4" /> },
    { id: "about", label: t.navAbout, icon: <Info className="h-4 w-4" /> },
  ];

  const themeOptions: { id: ThemeMode; label: string; icon: React.ReactNode }[] = [
    { id: "system", label: t.themeSystem, icon: <Monitor className="h-3.5 w-3.5" /> },
    { id: "light", label: t.themeLight, icon: <Sun className="h-3.5 w-3.5" /> },
    { id: "dark", label: t.themeDark, icon: <Moon className="h-3.5 w-3.5" /> },
  ];

  const SettingRow: React.FC<{
    title: string;
    desc?: string;
    right: React.ReactNode;
    borderTop?: boolean;
  }> = ({ title, desc, right, borderTop }) => (
    <div
      className={`flex items-center justify-between gap-4 px-5 py-3.5 ${
        borderTop ? "border-t border-slate-100 dark:border-slate-800/80" : ""
      }`}
    >
      <div className="min-w-0">
        <div className="text-[13px] font-medium text-slate-900 dark:text-slate-100">
          {title}
        </div>
        {desc && (
          <div className="mt-0.5 text-[11.5px] text-slate-500 dark:text-slate-400">
            {desc}
          </div>
        )}
      </div>
      <div className="shrink-0">{right}</div>
    </div>
  );

  return (
    <div className="flex h-screen w-screen overflow-hidden bg-[#F4F7FC] text-slate-900 transition-colors duration-150 dark:bg-slate-950 dark:text-slate-100">
      {/* Left Navigation Sidebar */}
      <aside className="flex w-56 shrink-0 flex-col justify-between border-r border-slate-200/90 bg-white/95 p-4 dark:border-slate-800/80 dark:bg-slate-900/70">
        <div>
          <div className="mb-6 flex items-center gap-2.5 px-1.5">
            <MoeFlyoutIcon className="h-9 w-9 shrink-0 drop-shadow-2xs" />
            <div>
              <MoeFlyoutWordmark className="text-[17px] leading-tight" />
              <div className="text-[10px] font-medium text-slate-400 dark:text-slate-500">
                by Moebyte
              </div>
            </div>
          </div>

          <nav className="space-y-1">
            {navItems.map((item) => {
              const active = activeTab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setActiveTab(item.id)}
                  className={`flex w-full items-center gap-2.5 rounded-xl px-3 py-2.5 text-left text-xs font-medium transition cursor-pointer ${
                    active
                      ? "bg-[#2563EB]/10 text-[#2563EB] ring-1 ring-[#2563EB]/20 dark:bg-blue-500/15 dark:text-blue-300 dark:ring-blue-500/30"
                      : "text-slate-600 hover:bg-slate-100 hover:text-slate-900 dark:text-slate-400 dark:hover:bg-slate-800/60 dark:hover:text-slate-200"
                  }`}
                >
                  {item.icon}
                  <span>{item.label}</span>
                </button>
              );
            })}
          </nav>
        </div>

        {/* Bottom Theme Switcher & Quick Preview Actions */}
        <div className="space-y-2.5">
          <div className="grid grid-cols-3 gap-1 rounded-xl border border-slate-200/90 bg-slate-100/80 p-1 dark:border-slate-800 dark:bg-slate-950/70">
            {themeOptions.map((opt) => {
              const active = config.theme === opt.id;
              return (
                <button
                  key={opt.id}
                  type="button"
                  onClick={() => void updateConfig({ theme: opt.id })}
                  title={opt.label}
                  className={`flex items-center justify-center rounded-lg py-1.5 transition cursor-pointer ${
                    active
                      ? "bg-white text-[#2563EB] shadow-xs dark:bg-slate-800 dark:text-blue-400"
                      : "text-slate-500 hover:text-slate-800 dark:text-slate-400 dark:hover:text-slate-200"
                  }`}
                >
                  {opt.icon}
                </button>
              );
            })}
          </div>

          <div className="space-y-1.5">
            <button
              type="button"
              onClick={() => void invoke("preview_volume_flyout")}
              className="flex w-full items-center justify-center gap-1.5 rounded-xl bg-[#2563EB] px-3 py-2 text-xs font-medium text-white shadow-xs transition hover:bg-blue-700 cursor-pointer"
            >
              <Volume2 className="h-3.5 w-3.5" />
              <span>{t.previewVolume}</span>
            </button>
            <button
              type="button"
              onClick={() =>
                void invoke("preview_lock_flyout", { key: "capsLock", isOn: true })
              }
              className="flex w-full items-center justify-center gap-1.5 rounded-xl border border-slate-200 bg-slate-50 px-3 py-2 text-xs font-medium text-slate-700 transition hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
            >
              <Keyboard className="h-3.5 w-3.5" />
              <span>{t.previewCapsOn}</span>
            </button>
          </div>
        </div>
      </aside>

      {/* Main Content */}
      <main className="flex-1 overflow-y-auto p-6">
        <div className="mx-auto max-w-3xl space-y-5">
          <header className="flex items-center justify-between">
            <div>
              <h1 className="text-xl font-semibold tracking-tight text-slate-900 dark:text-slate-100">
                {navItems.find((i) => i.id === activeTab)?.label}
              </h1>
              {activeTab === "about" && (
                <p className="mt-0.5 text-xs text-slate-500 dark:text-slate-400">
                  {t.about.subtitle}
                </p>
              )}
            </div>
            <div
              className={`flex items-center gap-1 rounded-full bg-emerald-500/15 px-2.5 py-1 text-xs font-medium text-emerald-700 transition-opacity duration-200 dark:text-emerald-300 ${
                savedNotice ? "opacity-100" : "opacity-0"
              }`}
            >
              <Check className="h-3.5 w-3.5" />
              <span>{t.saved}</span>
            </div>
          </header>

          {errorToast && (
            <div className="rounded-xl border border-amber-500/30 bg-amber-50/80 px-3.5 py-2.5 text-xs text-amber-800 dark:bg-amber-500/10 dark:text-amber-300">
              {errorToast}
            </div>
          )}

          {activeTab === "general" && (
            <div className="space-y-5">
              <section>
                <div className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                  {t.secAppearance}
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <SettingRow
                    title={t.language}
                    desc={t.languageDesc}
                    right={
                      <select
                        value={config.language}
                        onChange={(e) =>
                          void updateConfig({
                            language: e.target.value as AppConfig["language"],
                          })
                        }
                        className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs text-slate-800 outline-none focus:border-[#2563EB] cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
                      >
                        <option value="zh">简体中文</option>
                        <option value="en">English</option>
                      </select>
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.followAccent}
                    desc={t.followAccentDesc}
                    right={
                      <div className="flex items-center gap-2.5">
                        <span
                          className="h-4 w-4 rounded-full ring-1 ring-black/15 dark:ring-white/20"
                          style={{ backgroundColor: sysTheme.accentColor }}
                          title={sysTheme.accentColor}
                        />
                        <FluentToggle
                          checked={config.followAccentColor}
                          onChange={(v) =>
                            void updateConfig({ followAccentColor: v })
                          }
                        />
                      </div>
                    }
                  />
                </div>
              </section>

              <section>
                <div className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                  {t.secStartup}
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <SettingRow
                    title={t.autoStart}
                    desc={t.autoStartDesc}
                    right={
                      <FluentToggle
                        checked={config.autoStart}
                        onChange={(v) => void updateConfig({ autoStart: v })}
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.elevatedAutoStart}
                    desc={t.elevatedAutoStartDesc}
                    right={
                      <FluentToggle
                        checked={config.elevatedAutoStart}
                        onChange={(v) =>
                          void updateConfig({ elevatedAutoStart: v })
                        }
                      />
                    }
                  />
                </div>
              </section>
            </div>
          )}

          {activeTab === "placement" && (
            <div className="space-y-5">
              <section>
                <div className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                  {t.secPosition}
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <div className="p-5">
                    <div className="text-[13px] font-medium text-slate-900 dark:text-slate-100">
                      {t.positionLabel}
                    </div>
                    <div className="mt-0.5 mb-3.5 text-[11.5px] text-slate-500 dark:text-slate-400">
                      {t.positionDesc}
                    </div>
                    <div className="grid grid-cols-3 gap-2.5 rounded-xl border border-slate-200/80 bg-slate-100/70 p-3 dark:border-slate-800 dark:bg-slate-950/60">
                      {POSITIONS.map((pos) => {
                        const selected = config.flyoutPosition === pos;
                        return (
                          <button
                            key={pos}
                            type="button"
                            onClick={() =>
                              void updateConfig({ flyoutPosition: pos })
                            }
                            className={`flex h-11 items-center justify-center gap-1.5 rounded-xl border text-xs font-medium transition cursor-pointer ${
                              selected
                                ? "border-transparent bg-[#2563EB] text-white shadow-xs"
                                : "border-slate-200/90 bg-white text-slate-700 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-800/80 dark:text-slate-200 dark:hover:bg-slate-700"
                            }`}
                          >
                            <Monitor className="h-3.5 w-3.5 opacity-75" />
                            <span>{t.positions[pos]}</span>
                          </button>
                        );
                      })}
                    </div>
                  </div>

                  <SettingRow
                    borderTop
                    title={`${t.offsetX} (${config.offsetX} px)`}
                    right={
                      <input
                        type="range"
                        min={-200}
                        max={200}
                        step={4}
                        value={config.offsetX}
                        onChange={(e) =>
                          void updateConfig({ offsetX: Number(e.target.value) })
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={`${t.offsetY} (${config.offsetY} px)`}
                    right={
                      <input
                        type="range"
                        min={0}
                        max={200}
                        step={4}
                        value={config.offsetY}
                        onChange={(e) =>
                          void updateConfig({ offsetY: Number(e.target.value) })
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.followCursorMonitor}
                    desc={t.followCursorMonitorDesc}
                    right={
                      <FluentToggle
                        checked={config.followCursorMonitor}
                        onChange={(v) =>
                          void updateConfig({ followCursorMonitor: v })
                        }
                      />
                    }
                  />
                </div>
              </section>

              <section>
                <div className="mb-2 flex items-center justify-between px-1">
                  <span className="text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                    {t.secSize}
                  </span>
                  <button
                    type="button"
                    onClick={() => {
                      void updateConfig({
                        flyoutScale: 100,
                        volumeWidth: 256,
                        volumeHeight: 58,
                        lockWidth: 212,
                        lockHeight: 60,
                        fontSize: 15,
                      }).then(() => void invoke("preview_volume_flyout"));
                    }}
                    className="text-[11.5px] font-medium text-[#2563EB] hover:underline cursor-pointer dark:text-blue-400"
                  >
                    {t.resetSize}
                  </button>
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <SettingRow
                    title={`${t.flyoutScale} (${config.flyoutScale}%)`}
                    desc={t.flyoutScaleDesc}
                    right={
                      <input
                        type="range"
                        min={70}
                        max={180}
                        step={5}
                        value={config.flyoutScale}
                        onChange={(e) =>
                          void updateConfig({
                            flyoutScale: Number(e.target.value),
                          }).then(() => void invoke("preview_volume_flyout"))
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={`${t.volumeWidth} (${config.volumeWidth} px)`}
                    right={
                      <input
                        type="range"
                        min={180}
                        max={520}
                        step={4}
                        value={config.volumeWidth}
                        onChange={(e) =>
                          void updateConfig({
                            volumeWidth: Number(e.target.value),
                          }).then(() => void invoke("preview_volume_flyout"))
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={`${t.volumeHeight} (${config.volumeHeight} px)`}
                    right={
                      <input
                        type="range"
                        min={40}
                        max={140}
                        step={2}
                        value={config.volumeHeight}
                        onChange={(e) =>
                          void updateConfig({
                            volumeHeight: Number(e.target.value),
                          }).then(() => void invoke("preview_volume_flyout"))
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={`${t.lockWidth} (${config.lockWidth} px)`}
                    right={
                      <input
                        type="range"
                        min={160}
                        max={480}
                        step={4}
                        value={config.lockWidth}
                        onChange={(e) =>
                          void updateConfig({
                            lockWidth: Number(e.target.value),
                          }).then(() =>
                            void invoke("preview_lock_flyout", {
                              key: "capsLock",
                              isOn: true,
                            }),
                          )
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={`${t.lockHeight} (${config.lockHeight} px)`}
                    right={
                      <input
                        type="range"
                        min={44}
                        max={140}
                        step={2}
                        value={config.lockHeight}
                        onChange={(e) =>
                          void updateConfig({
                            lockHeight: Number(e.target.value),
                          }).then(() =>
                            void invoke("preview_lock_flyout", {
                              key: "capsLock",
                              isOn: true,
                            }),
                          )
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={`${t.fontSize} (${config.fontSize} px)`}
                    desc={t.fontSizeDesc}
                    right={
                      <input
                        type="range"
                        min={10}
                        max={28}
                        step={1}
                        value={config.fontSize}
                        onChange={(e) =>
                          void updateConfig({
                            fontSize: Number(e.target.value),
                          }).then(() =>
                            void invoke("preview_lock_flyout", {
                              key: "capsLock",
                              isOn: true,
                            }),
                          )
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <div className="border-t border-slate-100 px-5 py-2.5 text-[11px] text-slate-400 dark:border-slate-800/80 dark:text-slate-500">
                    {t.sizeDragTip}
                  </div>
                </div>
              </section>

              <section>
                <div className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                  {t.secBehavior}
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <SettingRow
                    title={`${t.duration} (${(config.durationMs / 1000).toFixed(1)}s)`}
                    desc={t.durationDesc}
                    right={
                      <input
                        type="range"
                        min={800}
                        max={6000}
                        step={200}
                        value={config.durationMs}
                        onChange={(e) =>
                          void updateConfig({
                            durationMs: Number(e.target.value),
                          })
                        }
                        className="w-44 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.fullscreenMode}
                    desc={t.fullscreenModeDesc}
                    right={
                      <select
                        value={config.fullscreenMode}
                        onChange={(e) =>
                          void updateConfig({
                            fullscreenMode: e.target.value as FullscreenMode,
                          })
                        }
                        className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs text-slate-800 outline-none focus:border-[#2563EB] cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
                      >
                        <option value="allow">{t.fullscreenAllow}</option>
                        <option value="compact">{t.fullscreenCompact}</option>
                        <option value="hide">{t.fullscreenHide}</option>
                      </select>
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.compactMode}
                    desc={t.compactModeDesc}
                    right={
                      <FluentToggle
                        checked={config.compactMode}
                        onChange={(v) => void updateConfig({ compactMode: v })}
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.enableAnimations}
                    desc={t.enableAnimationsDesc}
                    right={
                      <FluentToggle
                        checked={config.enableAnimations}
                        onChange={(v) =>
                          void updateConfig({ enableAnimations: v })
                        }
                      />
                    }
                  />
                </div>
              </section>
            </div>
          )}

          {activeTab === "features" && (
            <div className="space-y-5">
              <section>
                <div className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                  {t.secVolume}
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <SettingRow
                    title={t.volumeEnabled}
                    desc={t.volumeEnabledDesc}
                    right={
                      <FluentToggle
                        checked={config.volumeEnabled}
                        onChange={(v) =>
                          void updateConfig({ volumeEnabled: v })
                        }
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.interceptVolumeKeys}
                    desc={t.interceptVolumeKeysDesc}
                    right={
                      <FluentToggle
                        checked={config.interceptVolumeKeys}
                        onChange={(v) =>
                          void updateConfig({ interceptVolumeKeys: v })
                        }
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.volumeShowDevice}
                    desc={t.volumeShowDeviceDesc}
                    right={
                      <FluentToggle
                        checked={config.volumeShowDeviceName}
                        onChange={(v) =>
                          void updateConfig({ volumeShowDeviceName: v })
                        }
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={`${t.volumeScrollStep} (${config.volumeScrollStep}%)`}
                    desc={t.volumeScrollStepDesc}
                    right={
                      <input
                        type="range"
                        min={1}
                        max={10}
                        step={1}
                        value={config.volumeScrollStep}
                        onChange={(e) =>
                          void updateConfig({
                            volumeScrollStep: Number(e.target.value),
                          })
                        }
                        className="w-36 accent-[#2563EB] cursor-pointer"
                      />
                    }
                  />
                </div>
              </section>

              <section>
                <div className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                  {t.secLockKeys}
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <SettingRow
                    title={t.lockKeysEnabled}
                    desc={t.lockKeysEnabledDesc}
                    right={
                      <FluentToggle
                        checked={config.lockKeysEnabled}
                        onChange={(v) =>
                          void updateConfig({ lockKeysEnabled: v })
                        }
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.lockCaps}
                    right={
                      <FluentToggle
                        checked={config.lockCaps}
                        onChange={(v) => void updateConfig({ lockCaps: v })}
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.lockNum}
                    right={
                      <FluentToggle
                        checked={config.lockNum}
                        onChange={(v) => void updateConfig({ lockNum: v })}
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.lockScroll}
                    right={
                      <FluentToggle
                        checked={config.lockScroll}
                        onChange={(v) => void updateConfig({ lockScroll: v })}
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.lockInsert}
                    right={
                      <FluentToggle
                        checked={config.lockInsert}
                        onChange={(v) => void updateConfig({ lockInsert: v })}
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.lockOnlyWhenOn}
                    desc={t.lockOnlyWhenOnDesc}
                    right={
                      <FluentToggle
                        checked={config.lockOnlyWhenOn}
                        onChange={(v) =>
                          void updateConfig({ lockOnlyWhenOn: v })
                        }
                      />
                    }
                  />
                  <div className="flex flex-wrap gap-2 border-t border-slate-100 px-5 py-3.5 dark:border-slate-800/80">
                    <button
                      type="button"
                      onClick={() =>
                        void invoke("preview_lock_flyout", {
                          key: "capsLock",
                          isOn: true,
                        })
                      }
                      className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                    >
                      {t.previewCapsOn}
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void invoke("preview_lock_flyout", {
                          key: "capsLock",
                          isOn: false,
                        })
                      }
                      className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                    >
                      {t.previewCapsOff}
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void invoke("preview_lock_flyout", {
                          key: "numLock",
                          isOn: true,
                        })
                      }
                      className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                    >
                      {t.previewNumOn}
                    </button>
                    <button
                      type="button"
                      onClick={() =>
                        void invoke("preview_lock_flyout", {
                          key: "insert",
                          isOn: true,
                        })
                      }
                      className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                    >
                      {t.previewInsert}
                    </button>
                  </div>
                </div>
              </section>

              {/* Lightweight Native Extra Modules */}
              <section>
                <div className="mb-2 px-1 text-[11px] font-semibold uppercase tracking-wider text-slate-400 dark:text-slate-500">
                  {t.secExtras}
                </div>
                <div className="overflow-hidden rounded-2xl border border-slate-200/80 bg-white shadow-xs dark:border-slate-800/80 dark:bg-slate-900/75">
                  <SettingRow
                    title={t.micMuteEnabled}
                    desc={t.micMuteEnabledDesc}
                    right={
                      <FluentToggle
                        checked={config.micMuteEnabled}
                        onChange={(v) =>
                          void updateConfig({ micMuteEnabled: v })
                        }
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.micMuteHotkey}
                    right={
                      <select
                        value={config.micMuteHotkey}
                        onChange={(e) =>
                          void updateConfig({
                            micMuteHotkey: e.target.value as MicHotkeyPreset,
                          })
                        }
                        className="rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs text-slate-800 outline-none focus:border-[#2563EB] cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200"
                      >
                        <option value="ctrl+alt+m">Ctrl + Alt + M</option>
                        <option value="ctrl+shift+m">Ctrl + Shift + M</option>
                        <option value="alt+m">Alt + M</option>
                        <option value="pause">Pause / Break</option>
                        <option value="none">{t.micHotkeyNone}</option>
                      </select>
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.brightnessEnabled}
                    desc={t.brightnessEnabledDesc}
                    right={
                      <FluentToggle
                        checked={config.brightnessEnabled}
                        onChange={(v) =>
                          void updateConfig({ brightnessEnabled: v })
                        }
                      />
                    }
                  />
                  <SettingRow
                    borderTop
                    title={t.mediaEnabled}
                    desc={t.mediaEnabledDesc}
                    right={
                      <FluentToggle
                        checked={config.mediaEnabled}
                        onChange={(v) => void updateConfig({ mediaEnabled: v })}
                      />
                    }
                  />
                  <div className="flex flex-wrap gap-2 border-t border-slate-100 px-5 py-3.5 dark:border-slate-800/80">
                    <button
                      type="button"
                      onClick={() => void invoke("preview_mic_flyout")}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                    >
                      <Mic className="h-3.5 w-3.5" />
                      <span>{t.previewMic}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => void invoke("preview_brightness_flyout")}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                    >
                      <Sun className="h-3.5 w-3.5" />
                      <span>{t.previewBrightness}</span>
                    </button>
                    <button
                      type="button"
                      onClick={() => void invoke("preview_media_flyout")}
                      className="inline-flex items-center gap-1.5 rounded-lg border border-slate-200 bg-slate-50 px-3 py-1.5 text-xs font-medium text-slate-700 hover:bg-slate-100 cursor-pointer dark:border-slate-700 dark:bg-slate-800 dark:text-slate-200 dark:hover:bg-slate-700"
                    >
                      <Music className="h-3.5 w-3.5" />
                      <span>{t.previewMedia}</span>
                    </button>
                  </div>
                </div>
              </section>
            </div>
          )}

          {activeTab === "about" && (
            <AboutPage
              config={config}
              onUpdate={updateConfig}
              autoCheckToken={autoCheckToken}
              justUpdated={initialNav.justUpdated}
            />
          )}
        </div>
      </main>
    </div>
  );
};
