export type FlyoutPosition =
  | "top-left"
  | "top-center"
  | "top-right"
  | "bottom-left"
  | "bottom-center"
  | "bottom-right";

export type ThemeMode = "system" | "dark" | "light";
export type Language = "zh" | "en";

export interface AppConfig {
  language: Language;
  theme: ThemeMode;
  followAccentColor: boolean;
  autoStart: boolean;
  updateRepo: string;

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
}

export interface SystemTheme {
  isDark: boolean;
  accentColor: string;
}

export interface VolumeState {
  volume: number;
  muted: boolean;
  deviceName: string;
  available: boolean;
}

export type LockKeyKind = "capsLock" | "numLock" | "scrollLock" | "insert";

export interface LockKeyEvent {
  key: LockKeyKind;
  isOn: boolean;
}

export type FlyoutContent =
  | ({ kind: "volume" } & VolumeState)
  | ({ kind: "lockKey" } & LockKeyEvent);

export interface FlyoutPayload {
  seq: number;
  content: FlyoutContent;
  theme: SystemTheme;
  config: AppConfig;
}
