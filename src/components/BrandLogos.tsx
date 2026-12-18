import React from "react";

/**
 * MoeFlyout geometric vector icon — floating HUD flyout card + icy-cyan indicator pill,
 * matching FlowBar & Moebyte's flat #2563EB / #FFFFFF / #A5F3FC visual system.
 */
export const MoeFlyoutIcon: React.FC<{ className?: string }> = ({
  className = "h-8 w-8",
}) => (
  <svg
    viewBox="0 0 128 128"
    fill="none"
    className={className}
    aria-label="MoeFlyout Icon"
  >
    <rect x="4" y="4" width="120" height="120" rx="32" fill="#2563EB" />
    {/* Main floating white HUD flyout pill */}
    <rect x="24" y="34" width="80" height="42" rx="15" fill="#FFFFFF" />
    {/* Minimal HUD status dot + rounded control bar inside the flyout */}
    <circle cx="43" cy="55" r="6.5" fill="#2563EB" />
    <rect x="57" y="49.5" width="33" height="11" rx="5.5" fill="#2563EB" />
    {/* Icy-cyan floating indicator pill beneath (mirrors Lock Key bar & FlowBar's #A5F3FC bars) */}
    <rect x="38" y="86" width="52" height="14" rx="7" fill="#A5F3FC" />
  </svg>
);

export const MoeFlyoutWordmark: React.FC<{ className?: string }> = ({
  className = "text-base",
}) => (
  <span className={`font-extrabold tracking-tight ${className}`}>
    <span className="text-[#172B4D] dark:text-slate-100">Moe</span>
    <span className="text-[#2563EB] dark:text-blue-400">Flyout</span>
  </span>
);

export const MoebyteBadge: React.FC<{ compact?: boolean }> = ({
  compact = false,
}) => (
  <div className="inline-flex items-center gap-2">
    <svg
      viewBox="0 0 128 128"
      fill="none"
      className={compact ? "h-5 w-5" : "h-9 w-9"}
      aria-label="Moebyte Brand Icon"
    >
      <rect x="4" y="4" width="120" height="120" rx="32" fill="#2563EB" />
      <path
        d="M64 72 L86 44 C90 39 98 42 98 49 V88"
        stroke="#A5F3FC"
        strokeWidth="18"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
      <path
        d="M30 88 V49 C30 42 38 39 42 44 L66 74"
        stroke="#FFFFFF"
        strokeWidth="18"
        strokeLinecap="round"
        strokeLinejoin="round"
      />
    </svg>
    <span
      className={`font-extrabold tracking-tight ${compact ? "text-xs" : "text-lg"}`}
    >
      <span className="text-[#172B4D] dark:text-slate-100">Moe</span>
      <span className="text-[#2563EB] dark:text-blue-400">byte</span>
    </span>
  </div>
);
