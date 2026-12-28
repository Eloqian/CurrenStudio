import { MonitorSmartphone } from "lucide-react";
import { AboutCard } from "./AboutCard";
import { NotificationsCard, RestCard } from "./AutomationCard";
import { DiagnosticsCard } from "./DiagnosticsCard";
import { DockButton, EmulatorPicker } from "./EmulatorPicker";
import { PicturesCard } from "./PicturesCard";
import { ProfilesCard } from "./ProfilesCard";
import { WindowCard } from "./WindowCard";
import { Card, SectionTitle } from "../ui/Primitives";

export function SettingsTab() {
  return (
    <div className="grid lg:grid-cols-2 gap-4 items-start">
      <div className="flex flex-col gap-4 min-w-0">
        <Card hero className="p-5 flex flex-col gap-4">
          <SectionTitle icon={MonitorSmartphone} title="连接模拟器" action={<DockButton />} />
          <EmulatorPicker />
        </Card>
        <RestCard />
        <WindowCard />
      </div>
      <div className="flex flex-col gap-4 min-w-0">
        <ProfilesCard />
        <NotificationsCard />
        <PicturesCard />
        <DiagnosticsCard />
        <AboutCard />
      </div>
    </div>
  );
}
