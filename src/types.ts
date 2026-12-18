export type FlyoutPosition =
  | "top-left"
  | "top-center"
  | "top-right"
  | "bottom-left"
  | "bottom-center"
  | "bottom-right";

export type ThemeMode = "system" | "dark" | "light";
export type Language = "zh" | "en";
export type FullscreenMode = "allow" | "compact" | "hide";
export type MicHotkeyPreset = "ctrl+alt+m" | "ctrl+shift+m" | "alt+m" | "pause" | "none";

export interface AppConfig {
  language: Language;
  theme: ThemeMode;
  followAccentColor: boolean;
  autoStart: boolean;
  elevatedAutoStart: boolean;
  updateRepo: string;
  updateMirror: string;

  flyoutPosition: FlyoutPosition;
  offsetX: number;
  offsetY: number;
  durationMs: number;
  compactMode: boolean;
  flyoutScale: number;
  volumeWidth: number;
  volumeHeight: number;
  lockWidth: number;
  lockHeight: number;
  fontSize: number;
  enableAnimations: boolean;
  followCursorMonitor: boolean;
  fullscreenMode: FullscreenMode;

  volumeEnabled: boolean;
  interceptVolumeKeys: boolean;
  volumeShowDeviceName: boolean;
  volumeScrollStep: number;

  lockKeysEnabled: boolean;
  lockCaps: boolean;
  lockNum: boolean;
  lockScroll: boolean;
  lockInsert: boolean;
  lockOnlyWhenOn: boolean;

  micMuteEnabled: boolean;
  micMuteHotkey: MicHotkeyPreset;

  brightnessEnabled: boolean;
  mediaEnabled: boolean;
}

export interface SystemTheme {
  isDark: boolean;
  accentColor: string;
}
