// An element as wide as the space between the page's rails, centred: 10 px
// in from each edge, or the 1232 px column's edges. Here and not in
// frame.tsx, which is a client module, so server components can read it.
export const RAILS_WIDE = "mx-auto w-[min(1232px,calc(100%-20px))]";
