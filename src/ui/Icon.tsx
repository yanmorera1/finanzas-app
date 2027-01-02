const PATHS = {
  plus: "M12 5v14M5 12h14",
  trash: "M4.500 7h15M9.500 7V4.500h5V7M6.500 7l.8 12.500h9.400L17.500 7M10 10.500v5.500M14 10.500v5.500",
  edit: "M4 20l1.200-4.600L16 4.600a2 2 0 0 1 2.800 0l.6.6a2 2 0 0 1 0 2.800L8.600 18.800zM14 6.600l3.400 3.400",
  refresh: "M19.500 12a7.500 7.500 0 1 1-2.200-5.300L19.500 9M19.500 4.500V9H15",
  undo: "M8.500 5L4.500 9l4 4M4.500 9H14a5 5 0 0 1 0 10h-4",
  close: "M6.500 6.500l11 11M17.500 6.500l-11 11",
  check: "M5 12.500l4.500 4.500L19 7.500",
  arrow: "M5 12h14M13 6l6 6-6 6",
  mail: "M4 6h16v12H4zM4 7l8 6.500L20 7",
  bag: "M5.500 8.500h13l1 11h-15zM9 8.500V7a3 3 0 0 1 6 0v1.500",
  pay: "M3.500 6.500h17v11h-17zM12 9.500a2.500 2.500 0 1 0 0 5 2.500 2.500 0 0 0 0-5M6.500 12h.01M17.500 12h.01",
  split: "M12 20v-7M12 13L6 6M12 13l6-7M6 10V6h4M14 6h4v4",
  calendar: "M4.500 6h15v13.500h-15zM4.500 10.500h15M8.500 3.500V7M15.500 3.500V7",
  folder: "M3.500 6h6l2 2.500h9V18.500h-17z",
  copy: "M9 9h10.500v10.500H9zM15 9V4.500H4.500V15H9",
  link: "M10 14a4 4 0 0 0 5.700 0l3-3A4 4 0 0 0 13 5.300l-1 1M14 10a4 4 0 0 0-5.700 0l-3 3A4 4 0 0 0 11 18.700l1-1",
  move: "M12 4v16M4 12h16M9.500 6.500L12 4l2.500 2.500M9.500 17.500L12 20l2.500-2.500M6.500 9.500L4 12l2.500 2.500M17.500 9.500L20 12l-2.500 2.500",
  budget: "M12 4a8 8 0 1 0 8 8h-8zM15.500 4.300a8 8 0 0 1 4.200 4.200h-4.200z",
  list: "M9 6.500h11M9 12h11M9 17.500h11M4.500 6.500h.01M4.500 12h.01M4.500 17.500h.01",
  wallet: "M4 7.500h16v11.500H4zM4 7.500L15.500 4v3.500M15.500 13.200h.01",
  card: "M3.500 6h17v12h-17zM3.500 10h17M7 14.500h3.500",
  settings: "M4 7h9M17 7h3M4 17h3M11 17h9M15 4.800v4.400M9 14.800v4.400",
  flag: "M6 20.500V4M6 5h12l-2.500 4L18 13H6",
} as const;
export type IconName = keyof typeof PATHS;

/** Ícono de un botón. El texto de al lado dice lo mismo, así que no se lee en voz alta. */
export function Icon({ name }: { name: IconName }) {
  return <svg className="ico" viewBox="0 0 24 24" aria-hidden="true"><path d={PATHS[name]} /></svg>;
}
