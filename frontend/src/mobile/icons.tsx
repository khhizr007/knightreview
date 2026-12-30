// Icons the mobile screens add to the shared set (components/icons.tsx). 24 px line icons.

const I = { width: 24, height: 24, viewBox: "0 0 24 24", "aria-hidden": true, fill: "none" } as const;
const S = { stroke: "currentColor", strokeWidth: 2.2, strokeLinecap: "round", strokeLinejoin: "round" } as const;

export const MIcons = {
  back: (
    <svg {...I}>
      <path {...S} strokeWidth={2.5} d="M15 4.5L7.5 12l7.5 7.5" />
    </svg>
  ),
  prev: (
    <svg {...I}>
      <path {...S} strokeWidth={2.8} d="M14.5 5.5L8 12l6.5 6.5" />
    </svg>
  ),
  next: (
    <svg {...I}>
      <path {...S} strokeWidth={2.8} d="M9.5 5.5L16 12l-6.5 6.5" />
    </svg>
  ),
  more: (
    <svg {...I}>
      <circle cx="12" cy="5.5" r="1.9" fill="currentColor" />
      <circle cx="12" cy="12" r="1.9" fill="currentColor" />
      <circle cx="12" cy="18.5" r="1.9" fill="currentColor" />
    </svg>
  ),
  flip: (
    <svg {...I}>
      <path {...S} d="M7 4v15M3.5 15.5L7 19l3.5-3.5M17 20V5M13.5 8.5L17 5l3.5 3.5" />
    </svg>
  ),
  settings: (
    <svg {...I}>
      <g {...S} strokeWidth={2}>
        <path d="M10.1 3h3.8l.5 2.1a7.3 7.3 0 0 1 2.4 1.4l2.1-.6 1.9 3.3-1.6 1.4a7.3 7.3 0 0 1 0 2.8l1.6 1.4-1.9 3.3-2.1-.6a7.3 7.3 0 0 1-2.4 1.4l-.5 2.1h-3.8l-.5-2.1a7.3 7.3 0 0 1-2.4-1.4l-2.1.6-1.9-3.3 1.6-1.4a7.3 7.3 0 0 1 0-2.8L3.2 9.2l1.9-3.3 2.1.6a7.3 7.3 0 0 1 2.4-1.4Z" />
        <circle cx="12" cy="12" r="3" />
      </g>
    </svg>
  ),
  chevronDown: (
    <svg {...I} width={20} height={20}>
      <path {...S} strokeWidth={2.6} d="M6 9.5l6 6 6-6" />
    </svg>
  ),
  external: (
    <svg {...I} width={18} height={18}>
      <path {...S} d="M14 4.5h5.5V10M19.5 4.5L11 13M10 5.5H6a1.5 1.5 0 0 0-1.5 1.5v11A1.5 1.5 0 0 0 6 19.5h11a1.5 1.5 0 0 0 1.5-1.5v-4" />
    </svg>
  ),
  check: (
    <svg {...I} width={18} height={18}>
      <path {...S} strokeWidth={2.8} d="M5 12.5l4.5 4.5L19 7.5" />
    </svg>
  ),
  refresh: (
    <svg {...I}>
      <path {...S} d="M19.5 12a7.5 7.5 0 1 1-2.2-5.3M19.5 4v4.5H15" />
    </svg>
  ),
  star: (
    <svg {...I} width={18} height={18}>
      <path {...S} strokeWidth={2} d="M12 3.6l2.6 5.3 5.8.8-4.2 4.1 1 5.8L12 16.9l-5.2 2.7 1-5.8-4.2-4.1 5.8-.8Z" />
    </svg>
  ),
};
