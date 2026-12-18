import React, { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Lock,
  LockOpen,
  Volume,
  Volume1,
  Volume2,
  VolumeX,
} from "lucide-react";
import { getText } from "../i18n";
import type { FlyoutPayload } from "../types";

export const FlyoutView: React.FC = () => {
  const [payload, setPayload] = useState<FlyoutPayload | null>(null);
  const [visible, setVisible] = useState(false);
  const [localVol, setLocalVol] = useState<number | null>(null);
  const [hovered, setHovered] = useState(false);
  const draggingRef = useRef(false);

  useEffect(() => {
    document.body.classList.add("flyout-body");
    return () => document.body.classList.remove("flyout-body");
  }, []);

  useEffect(() => {
    const unlistenShow = listen<FlyoutPayload>("flyout:show", (event) => {
      const next = event.payload;
      setPayload(next);
      if (next.content.kind === "volume" && !draggingRef.current) {
        setLocalVol(next.content.volume);
      }
      setVisible(true);
    });

    const unlistenClosing = listen<number>("flyout:closing", () => {
      setVisible(false);
    });

    return () => {
      unlistenShow.then((fn) => fn());
      unlistenClosing.then((fn) => fn());
    };
  }, []);

  if (!payload) {
    return null;
  }

  const { content, config, theme } = payload;
  const t = getText(config.language);
  const isDark =
    config.theme === "dark" || (config.theme === "system" && theme.isDark);
  const accent = config.followAccentColor
    ? theme.accentColor
    : isDark
      ? "#60cdff"
      : "#0067c0";
  const compact = config.compactMode;

  const handleMouseEnter = () => {
    setHovered(true);
    void invoke("set_flyout_hover", { hovered: true });
  };

  const handleMouseLeave = () => {
    setHovered(false);
    draggingRef.current = false;
    void invoke("set_flyout_hover", { hovered: false });
  };

  const handleWheel = (e: React.WheelEvent) => {
    if (content.kind !== "volume") return;
    e.preventDefault();
    const step = config.volumeScrollStep || 2;
    const delta = e.deltaY < 0 ? step : -step;
    void invoke("step_volume", { delta });
  };

  const renderVolumeIcon = (vol: number, muted: boolean) => {
    const size = compact ? 17 : 19;
    if (muted || vol === 0) return <VolumeX size={size} strokeWidth={1.75} />;
    if (vol < 30) return <Volume size={size} strokeWidth={1.75} />;
    if (vol < 68) return <Volume1 size={size} strokeWidth={1.75} />;
    return <Volume2 size={size} strokeWidth={1.75} />;
  };

  return (
    <div
      onMouseEnter={handleMouseEnter}
      onMouseLeave={handleMouseLeave}
      onWheel={handleWheel}
      className={[
        "fluent-acrylic-surface flex flex-col justify-center",
        isDark ? "fluent-acrylic-dark" : "fluent-acrylic-light",
        config.enableAnimations ? "" : "flyout-no-anim",
        compact ? "px-3.5" : "px-4",
      ].join(" ")}
      style={
        {
          opacity: visible ? 1 : 0,
          "--accent": accent,
        } as React.CSSProperties
      }
    >
      {content.kind === "volume" ? (
        (() => {
          const vol = localVol ?? content.volume;
          const muted = content.muted;
          const effectiveVol = muted ? 0 : vol;
          const trackBg = isDark
            ? "rgba(255, 255, 255, 0.24)"
            : "rgba(0, 0, 0, 0.34)";
          const fillColor = muted
            ? isDark
              ? "rgba(255, 255, 255, 0.4)"
              : "rgba(0, 0, 0, 0.38)"
            : accent;

          return (
            <div className="flex flex-col gap-1 w-full">
              {!compact && config.volumeShowDeviceName && (
                <div className="flex items-center justify-between text-[11px] leading-none px-1">
                  <span
                    className="truncate max-w-[198px] font-normal opacity-60"
                    title={content.deviceName}
                  >
                    {content.deviceName}
                  </span>
                  {muted && (
                    <span className="opacity-60">{t.muted}</span>
                  )}
                </div>
              )}

              <div className="flex items-center gap-3 w-full">
                {/* Clean Thin-Stroke Speaker Mute Toggle */}
                <button
                  type="button"
                  onClick={() => void invoke("toggle_mute")}
                  className={[
                    "shrink-0 flex items-center justify-center rounded-md transition-colors cursor-pointer",
                    compact ? "w-7 h-7" : "w-8 h-8",
                    isDark
                      ? "hover:bg-white/10 active:bg-white/15"
                      : "hover:bg-black/6 active:bg-black/10",
                  ].join(" ")}
                  style={{
                    color: muted
                      ? isDark
                        ? "rgba(255,255,255,0.45)"
                        : "rgba(0,0,0,0.42)"
                      : isDark
                        ? "rgba(255,255,255,0.92)"
                        : "rgba(20,20,24,0.88)",
                  }}
                  title={muted ? t.muted : `${vol}%`}
                >
                  {renderVolumeIcon(vol, muted)}
                </button>

                {/* Crisp Fluent 2 4px Pill Track + Hover-Reveal WinUI 3 Thumb */}
                <div className="relative flex-1 h-6 flex items-center group">
                  <div
                    className="w-full h-[4px] rounded-full overflow-hidden"
                    style={{ backgroundColor: trackBg }}
                  >
                    <div
                      className="h-full rounded-full transition-[width] duration-75 ease-out"
                      style={{
                        width: `${effectiveVol}%`,
                        backgroundColor: fillColor,
                      }}
                    />
                  </div>

                  <div
                    className="pointer-events-none absolute top-1/2 -translate-y-1/2 -translate-x-1/2 flex items-center justify-center rounded-full transition-all duration-120"
                    style={{
                      left: `${effectiveVol}%`,
                      width: hovered ? "15px" : "0px",
                      height: hovered ? "15px" : "0px",
                      opacity: hovered ? 1 : 0,
                      backgroundColor: isDark ? "#3c3c42" : "#ffffff",
                      boxShadow: isDark
                        ? "0 1px 4px rgba(0,0,0,0.55), inset 0 0 0 1px rgba(255,255,255,0.16)"
                        : "0 1px 4px rgba(0,0,0,0.22), inset 0 0 0 1px rgba(0,0,0,0.08)",
                    }}
                  >
                    <div
                      className="w-[7px] h-[7px] rounded-full transition-transform duration-100 group-active:scale-75"
                      style={{ backgroundColor: fillColor }}
                    />
                  </div>

                  <input
                    type="range"
                    min={0}
                    max={100}
                    value={effectiveVol}
                    aria-label="Volume"
                    onMouseDown={() => {
                      draggingRef.current = true;
                    }}
                    onMouseUp={() => {
                      draggingRef.current = false;
                    }}
                    onChange={(e) => {
                      const nextVal = Number(e.target.value);
                      setLocalVol(nextVal);
                      void invoke("set_volume", { level: nextVal });
                    }}
                    className="absolute inset-0 w-full h-full opacity-0 cursor-pointer m-0"
                  />
                </div>

                {/* Clean Light-Weight Tabular Readout */}
                <div
                  className={[
                    "shrink-0 text-right font-normal tabular-nums select-none",
                    compact ? "w-6 text-[14px]" : "w-7 text-[15.5px]",
                    muted ? "opacity-45" : "opacity-90",
                  ].join(" ")}
                >
                  {vol}
                </div>
              </div>
            </div>
          );
        })()
      ) : (
        /* FluentFlyout-style minimal centered Lock Key flyout with bottom accent indicator bar */
        <div
          className={[
            "flex flex-col items-center justify-center w-full",
            compact ? "gap-1.5" : "gap-2.5",
          ].join(" ")}
        >
          <div className="flex items-center justify-center gap-2.5">
            {content.isOn || content.key === "insert" ? (
              <Lock
                size={compact ? 17 : 20}
                strokeWidth={1.85}
                className="shrink-0 opacity-90"
              />
            ) : (
              <LockOpen
                size={compact ? 17 : 20}
                strokeWidth={1.85}
                className="shrink-0 opacity-75"
              />
            )}
            <span
              className={[
                "font-normal tracking-tight whitespace-nowrap",
                compact ? "text-[14px]" : "text-[16px]",
              ].join(" ")}
            >
              {t.lockFlyoutText(content.key, content.isOn)}
            </span>
          </div>

          {/* Signature Centered Bottom Status Bar */}
          <div
            className="h-[4px] rounded-full transition-colors duration-150"
            style={{
              width: compact ? "52px" : "62px",
              backgroundColor:
                content.isOn || content.key === "insert"
                  ? accent
                  : isDark
                    ? "rgba(255, 255, 255, 0.24)"
                    : "rgba(0, 0, 0, 0.22)",
            }}
          />
        </div>
      )}
    </div>
  );
};
