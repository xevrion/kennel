import { Mailboxes } from "@/components/needs/mailboxes";
import { BandHead } from "@/components/ui/band";
import { Section } from "@/components/ui/frame";
import { SECTIONS } from "@/lib/sections";

// 06 Needs you: every tab a mailbox, its flag up while it waits on you.
export function NeedsYou() {
  return (
    <Section {...SECTIONS.needs}>
      <Mailboxes
        head={
          <BandHead
            title={["Know which one", "needs you."]}
            lede="Every tab shows when its agent is working, done or waiting on you."
          />
        }
      />
    </Section>
  );
}
