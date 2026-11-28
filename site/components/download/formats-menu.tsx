"use client";

import { Menu } from "@base-ui/react/menu";
import { DOWNLOADS, type Os } from "@/lib/release";

// The Linux formats menu that Formats in download.tsx loads once the page
// is in, so its menu library isn't part of what the first screen waits for.
export default function FormatsMenu({ os, className, label, children }: { os: Os; className: string; label?: string; children: React.ReactNode }) {
  const d = DOWNLOADS[os];
  return (
    <Menu.Root modal={false}>
      <Menu.Trigger className={className} aria-label={label} title={label}>
        {children}
      </Menu.Trigger>
      <Menu.Portal>
        <Menu.Positioner sideOffset={8} align="center" className="z-50 outline-none">
          <Menu.Popup className="dl-menu min-w-[15.5rem] origin-(--transform-origin) rounded-2xl bg-popover p-1.5 text-left shadow-[0_0_0_1px_var(--rule-hi),0_16px_40px_-12px_rgb(0_0_0/0.5)] outline-none">
            <p className="px-3 pt-1.5 pb-1 font-mono text-[11.5px] text-smoke">
              kennel for {d.name}
            </p>
            {d.assets.map((a) => (
              <Menu.LinkItem
                key={a.href}
                href={a.href}
                closeOnClick
                className="flex h-11 items-center justify-between gap-6 rounded-[10px] px-3 text-[14px] text-chalk outline-none data-[highlighted]:bg-foreground/[0.07]"
              >
                <span className="font-mono text-[13px]">{a.label}</span>
                <span className="text-[13px] text-smoke">{a.note}</span>
              </Menu.LinkItem>
            ))}
          </Menu.Popup>
        </Menu.Positioner>
      </Menu.Portal>
    </Menu.Root>
  );
}

