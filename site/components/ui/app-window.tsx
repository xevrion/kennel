// A window of the app, drawn on the page: the frame every drawing of kennel
// lives in, so the hero and the other sections read as the same app. As in
// the app (desktop/src/ui/chrome.rs), the window is the chrome's plane, the
// sidebar sits on it, and the pane is an island on it with a 6 px gutter
// round it and 10 px corners. The inside wears the app's own theme
// (--app-*, kennel in the dark and kennel light in the light) and the
// system's font; the page's brand stays outside the frame.
//
//   <AppWindow>
//     <aside>...sidebar...</aside>
//     <Island>...pane header and terminal...</Island>
//   </AppWindow>

export function AppWindow({
  className = "",
  bodyClassName = "",
  children,
}: {
  className?: string;
  bodyClassName?: string;
  children: React.ReactNode;
}) {
  return (
    <div className={`relative ${className}`}>
      <div className="window relative overflow-hidden font-app text-app-fg">
        <div className={bodyClassName}>{children}</div>
      </div>
    </div>
  );
}

// The pane area: an island on the chrome. In the dark the chrome round it is
// darker, so it stands by its fill; in the light by a hairline edge too.
export function Island({
  className = "",
  children,
  ...rest
}: React.ComponentProps<"section">) {
  return (
    <section
      {...rest}
      className={`relative min-w-0 overflow-hidden rounded-[10px] bg-app-bg shadow-[0_0_0_1px_var(--app-edge)] dark:shadow-none ${className}`}
    >
      {children}
    </section>
  );
}

// What floats over the window (a palette, a popover, a toast): the overlay
// plane, a firm edge and a shadow, as the app's layers are.
export const LAYER = "bg-app-overlay shadow-[0_0_0_1px_var(--app-float-edge),var(--app-shadow)]";
