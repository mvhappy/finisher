export { cn } from "./lib/cn.ts";
export {
  contrastRatio,
  oklchToSrgb,
  parseOklch,
  readColorTokens,
  toHex,
  type Oklch,
  type Srgb,
} from "./lib/color.ts";
export { readTokens, type TokenScope } from "./lib/tokens.ts";
export { FC_TOKEN_MAP, type FcTokenTarget } from "./theme/fc-token-map.ts";
export { BRAND_NAMES, BRANDS, type Brand, type BrandName } from "./lib/brands.ts";
export { BRANCH_HUES, hueForBranch, hueStyle, type Hue } from "./lib/hue.ts";
export { ICON_NAMES, type IconName } from "./lib/icons.ts";
export {
  clipBox,
  framesToPx,
  layoutClips,
  pxToFrames,
  rulerTicks,
  tickStep,
  timelineEnd,
  transitionBox,
  type ClipBox,
  type ClipSpan,
  type LaidClip,
  type RulerTick,
  type TimeScale,
} from "./lib/timeline.ts";
export { formatDuration, framesToShortTimecode, framesToTimecode, secondsToTimecode } from "./lib/timecode.ts";
export { resamplePeaks, waveformPath } from "./lib/waveform.ts";

// Foundations
export { Badge, type BadgeProps, type BadgeTone } from "./components/Badge.tsx";
export { BrandIcon, type BrandIconProps } from "./components/BrandIcon.tsx";
export { BranchChip, type BranchChipProps, type BranchStatus } from "./components/BranchChip.tsx";
export { Button, type ButtonProps, type ButtonSize, type ButtonVariant } from "./components/Button.tsx";
export { Field, Input, type FieldProps, type InputProps } from "./components/Field.tsx";
export { Icon, type IconProps } from "./components/Icon.tsx";
export { Mark, Wordmark, type MarkProps, type WordmarkProps } from "./components/Logo.tsx";
export { Screen, type ScreenAspect, type ScreenProps } from "./components/Screen.tsx";
export { Kbd, Panel, Timecode, type KbdProps, type PanelProps, type TimecodeProps } from "./components/Surface.tsx";
export { Terminal, type TerminalLine, type TerminalProps } from "./components/Terminal.tsx";

// Primitives (Base UI)
export {
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogTitle,
  DialogTrigger,
  type DialogCloseProps,
  type DialogContentProps,
  type DialogDescriptionProps,
  type DialogProps,
  type DialogTitleProps,
  type DialogTriggerProps,
} from "./components/Dialog.tsx";
export {
  Menu,
  MenuCheckboxItem,
  MenuContent,
  MenuGroup,
  MenuGroupLabel,
  MenuItem,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
  type MenuCheckboxItemProps,
  type MenuContentProps,
  type MenuGroupLabelProps,
  type MenuGroupProps,
  type MenuItemProps,
  type MenuProps,
  type MenuRadioGroupProps,
  type MenuRadioItemProps,
  type MenuSeparatorProps,
  type MenuTriggerProps,
} from "./components/Menu.tsx";
export {
  Popover,
  PopoverClose,
  PopoverContent,
  PopoverDescription,
  PopoverTitle,
  PopoverTrigger,
  type PopoverCloseProps,
  type PopoverContentProps,
  type PopoverDescriptionProps,
  type PopoverProps,
  type PopoverTitleProps,
  type PopoverTriggerProps,
} from "./components/Popover.tsx";
export { Select, type SelectItem, type SelectProps } from "./components/Select.tsx";
export { Tab, TabList, TabPanel, Tabs, type TabListProps, type TabPanelProps, type TabProps, type TabsProps } from "./components/Tabs.tsx";
export {
  ToastProvider,
  createToastManager,
  useToast,
  type ToastProviderProps,
  type ToastTone,
} from "./components/Toast.tsx";
export { Checkbox, Slider, Switch, type CheckboxProps, type SliderProps, type SwitchProps } from "./components/Toggles.tsx";
export { Tooltip, TooltipProvider, type TooltipProps, type TooltipProviderProps } from "./components/Tooltip.tsx";

// Editor
export { BranchBar, type BranchBarItem, type BranchBarProps, type BranchChanges } from "./components/BranchBar.tsx";
export {
  ApprovalCard,
  Composer,
  Conversation,
  Message,
  ToolCallRow,
  type ApprovalCardProps,
  type ApprovalState,
  type ComposerProps,
  type ConversationProps,
  type MessageProps,
  type ToolCallRowProps,
  type ToolCallStatus,
} from "./components/Conversation.tsx";
export {
  InspectorNumber,
  InspectorRow,
  InspectorSection,
  InspectorSelect,
  InspectorToggle,
  type InspectorNumberProps,
  type InspectorRowProps,
  type InspectorSectionProps,
  type InspectorSelectProps,
  type InspectorToggleProps,
} from "./components/Inspector.tsx";
export { Timeline, type TimelineLabels, type TimelineProps, type TimelineTrackData } from "./components/Timeline.tsx";
export {
  Playhead,
  TimelineClip,
  TimelineRuler,
  TimelineTransition,
  type PlayheadProps,
  type TimelineClipData,
  type TimelineClipProps,
  type TimelineRulerProps,
  type TimelineTransitionData,
  type TimelineTransitionProps,
  type TrackKind,
} from "./components/TimelineParts.tsx";
export {
  IconButton,
  Toolbar,
  ToolbarButton,
  ToolbarGroup,
  ToolbarSeparator,
  type IconButtonProps,
  type ToolbarButtonProps,
  type ToolbarGroupProps,
  type ToolbarProps,
  type ToolbarSeparatorProps,
} from "./components/Toolbar.tsx";
export {
  TransactionCard,
  type TransactionCardProps,
  type TransactionOp,
  type TransactionState,
} from "./components/TransactionCard.tsx";
export { Viewer, type ViewerLabels, type ViewerProps } from "./components/Viewer.tsx";
export { CaptionCue, Waveform, type CaptionCueProps, type WaveformProps } from "./components/Waveform.tsx";
