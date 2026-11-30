import { ChatWorkspace } from "@/components/chat-workspace";
import { chatEndpoint, maxRequestBytes } from "@/lib/config";

export const dynamic = "force-dynamic";

export default function Home() {
  return <ChatWorkspace maxRequestBytes={maxRequestBytes} chatUrl={chatEndpoint()} />;
}
