import { Laptop, Monitor, Smartphone } from "lucide-react";

export function DeviceIcon({ kind, className }: { kind: string; className?: string }) {
  switch (kind.toLowerCase()) {
    case "android":
    case "ios":
      return <Smartphone className={className} />;
    case "windows":
    case "linux":
      return <Monitor className={className} />;
    default:
      return <Laptop className={className} />;
  }
}
