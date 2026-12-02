import { Mailboxes } from "@/components/needs/mailboxes";
import { BandHead } from "@/components/ui/band";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 05 Needs you: every tab a mailbox, its flag up while it waits on you.
export function NeedsYou() {
  return (
    <Section {...SECTIONS.needs}>
      <Mailboxes
        head={
          <BandHead
            title={["Know which one", "needs you."]}
            lede="Claude and Codex tabs show when they're working, done, waiting on you or stopped on an error."
          />
        }
      />
    </Section>
  );
}
