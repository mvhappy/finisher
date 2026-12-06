/**
 * The Finisher icon set: 20 px glyphs drawn on one grid (live area 3 to 17),
 * one path each, stroked at 1.5 with round caps and joins by `Icon`.
 */
const circle = (cx: number, cy: number, r: number): string =>
  `M${cx + r} ${cy}a${r} ${r} 0 1 1-${2 * r} 0 ${r} ${r} 0 0 1 ${2 * r} 0Z`;

const box = (x: number, y: number, w: number, h: number, r = 1.5): string =>
  `M${x + r} ${y}h${w - 2 * r}a${r} ${r} 0 0 1 ${r} ${r}v${h - 2 * r}a${r} ${r} 0 0 1-${r} ${r}h-${w - 2 * r}a${r} ${r} 0 0 1-${r}-${r}v-${h - 2 * r}a${r} ${r} 0 0 1 ${r}-${r}Z`;

export const ICONS = {
  // Transport
  play: "M6.5 4.5v11l9-5.5-9-5.5Z",
  pause: "M7 4.5v11M13 4.5v11",
  "skip-back": "M5 4.5v11M15.5 4.5v11L7.5 10l8-5.5Z",
  "skip-forward": "M15 4.5v11M4.5 4.5v11l8-5.5-8-5.5Z",
  "step-back": "M11.5 5.5 7 10l4.5 4.5M14.5 5.5v9",
  "step-forward": "M8.5 5.5 13 10l-4.5 4.5M5.5 5.5v9",
  volume: "M3.5 8v4H6l3.5 3V5L6 8H3.5ZM12.5 7.5a3.5 3.5 0 0 1 0 5M14.5 5.5a6.5 6.5 0 0 1 0 9",
  mute: "M3.5 8v4H6l3.5 3V5L6 8H3.5ZM13 8l4 4M17 8l-4 4",
  fullscreen: "M4 7.5V4h3.5M12.5 4H16v3.5M16 12.5V16h-3.5M7.5 16H4v-3.5",
  "safe-zones": `${box(3, 4.5, 14, 11, 1)}M6.5 7.5h7v5h-7Z`,

  // Editing
  cut: `M7.2 7.3l9.3 7.2M7.2 12.7l9.3-7.2${circle(5.5, 6, 2)}${circle(5.5, 14, 2)}`,
  split: `${box(3, 7, 14, 6, 1)}M10 3.5v13`,
  trim: "M13 4.5h2.5v11H13M3.5 10h7M7.5 7l3 3-3 3",
  ripple: "M4.5 4.5v11M8 7l3 3-3 3M12.5 7l3 3-3 3",
  magnet: "M5 4.5v6a5 5 0 0 0 10 0v-6h-3v6a2 2 0 0 1-4 0v-6H5ZM5 7.5h3M12 7.5h3",
  transition: "M3.5 5.5v9L10 10 3.5 5.5ZM16.5 5.5v9L10 10l6.5-4.5Z",
  keyframe: "M10 4l6 6-6 6-6-6 6-6Z",
  marker: "M6 3.5h8v10l-4 3-4-3v-10Z",
  undo: "M7 4.5 3.5 8 7 11.5M3.5 8h8a4 4 0 0 1 0 8H9",
  redo: "M13 4.5 16.5 8 13 11.5M16.5 8h-8a4 4 0 0 0 0 8H11",

  // Branches and review
  branch: `M6 7v6M14 9c0 2.5-8 1.5-8 4${circle(6, 5, 2)}${circle(6, 15, 2)}${circle(14, 7, 2)}`,
  merge: `M6 7v6M6 7c0 3.5 3 6 6 6${circle(6, 5, 2)}${circle(6, 15, 2)}${circle(14, 13, 2)}`,
  compare: "M10 3.5v13M7 6H4.5a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1H7M13 6h2.5a1 1 0 0 1 1 1v6a1 1 0 0 1-1 1H13",
  review: `M2.5 10S5.5 4.5 10 4.5 17.5 10 17.5 10 14.5 15.5 10 15.5 2.5 10 2.5 10Z${circle(10, 10, 2.5)}`,
  accept: `${circle(10, 10, 7)}M6.8 10.3 9 12.5l4.2-4.6`,
  reject: `${circle(10, 10, 7)}M7.5 7.5l5 5M12.5 7.5l-5 5`,
  agent: "M10 3c.6 3.6 3.4 6.4 7 7-3.6.6-6.4 3.4-7 7-.6-3.6-3.4-6.4-7-7 3.6-.6 6.4-3.4 7-7Z",
  person: `${circle(10, 7, 3)}M4 16.5c.6-3 3-4.5 6-4.5s5.4 1.5 6 4.5`,
  terminal: "M4.5 6.5 8 10l-3.5 3.5M10.5 14h5",
  plugin: "M7.5 3v4M12.5 3v4M5 7h10v2.5a5 5 0 0 1-10 0V7ZM10 14.5V17",

  // Media kinds
  video: `${box(3, 4.5, 14, 11, 1)}M6.5 4.5v11M13.5 4.5v11M3 8h3.5M3 12h3.5M13.5 8H17M13.5 12H17`,
  audio: "M4 8.5v3M7 6v8M10 3.5v13M13 6.5v7M16 8.5v3",
  caption: `${box(3, 4.5, 14, 11)}M6 12.5h8M8 9.5h4`,
  image: `${box(3, 4, 14, 12)}M3.5 14l3.3-3.3a1 1 0 0 1 1.4 0L12 14.5M11 13.5l1.8-1.8a1 1 0 0 1 1.4 0l2.3 2.3${circle(12.5, 7.5, 1)}`,
  text: "M5 5.5h10M10 5.5v10M8 15.5h4",
  media: "M3 6.5A1.5 1.5 0 0 1 4.5 5h3l1.5 2h6.5A1.5 1.5 0 0 1 17 8.5V14a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 3 14V6.5Z",
  template: "M3.5 3.5h13v5h-13v-5ZM3.5 11.5h5v5h-5v-5ZM11.5 11.5h5v5h-5v-5Z",
  transcript: "M4 5.5h12M4 10h12M4 14.5h7",
  adjust: `M3.5 6H10M14 6h2.5M3.5 14H6M10 14h6.5${circle(12, 6, 2)}${circle(8, 14, 2)}`,

  // Interface
  search: `${circle(9, 9, 5)}M12.6 12.6l3.9 3.9`,
  settings: `${circle(10, 10, 2)}${circle(10, 10, 5)}M10 3v2M10 15v2M3 10h2M15 10h2M5.05 5.05l1.4 1.4M13.55 13.55l1.4 1.4M5.05 14.95l1.4-1.4M13.55 6.45l1.4-1.4`,
  download: "M10 3.5v9M6.5 9l3.5 3.5L13.5 9M4 16h12",
  external: "M8 5H5.5A1.5 1.5 0 0 0 4 6.5v8A1.5 1.5 0 0 0 5.5 16h8a1.5 1.5 0 0 0 1.5-1.5V12M11.5 4H16v4.5M16 4l-6.5 6.5",
  copy: `${box(7, 7, 9.5, 9.5)}M13 7V5a1.5 1.5 0 0 0-1.5-1.5H5A1.5 1.5 0 0 0 3.5 5v6.5A1.5 1.5 0 0 0 5 13h2`,
  check: "M4.5 10.5 8 14l7.5-8",
  close: "M5.5 5.5l9 9M14.5 5.5l-9 9",
  plus: "M10 4.5v11M4.5 10h11",
  minus: "M4.5 10h11",
  "chevron-up": "M5.5 12.5 10 8l4.5 4.5",
  "chevron-down": "M5.5 7.5 10 12l4.5-4.5",
  "chevron-left": "M12.5 5.5 8 10l4.5 4.5",
  "chevron-right": "M7.5 5.5 12 10l-4.5 4.5",
  "arrow-up": "M10 16V4.5M5.5 9 10 4.5 14.5 9",
  more: `${circle(4.5, 10, 0.5)}${circle(10, 10, 0.5)}${circle(15.5, 10, 0.5)}`,
  lock: `M6.5 9V6.5a3.5 3.5 0 0 1 7 0V9${box(4.5, 9, 11, 7.5)}`,
  time: `${circle(10, 10, 7)}M10 6v4l2.5 2`,
  warning: "M10 3.5 17.5 16h-15L10 3.5ZM10 8.5V12M10 14.2v.1",
  info: `${circle(10, 10, 7)}M10 9.5v4M10 6.6v.1`,
} as const;

export type IconName = keyof typeof ICONS;

export const ICON_NAMES = Object.keys(ICONS) as IconName[];
