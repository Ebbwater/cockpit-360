cask "cockpit-360" do
  version "0.1.1"

  on_arm do
    sha256 :no_check
    url "https://github.com/Ebbwater/cockpit-360/releases/download/v#{version}/Cockpit-360-macOS.zip"
  end

  on_intel do
    sha256 :no_check
    url "https://github.com/Ebbwater/cockpit-360/releases/download/v#{version}/Cockpit-360-macOS-x86_64.zip"
  end

  name "Cockpit 360"
  desc "Fast, standalone native desktop client for Linux Cockpit"
  homepage "https://github.com/Ebbwater/cockpit-360"

  depends_on macos: ">= :big_sur"

  app "Cockpit 360.app"
  binary "#{appdir}/Cockpit 360.app/Contents/MacOS/cockpit-360"

  zap trash: [
    "~/Library/Application Support/cockpit-360",
    "~/Library/Preferences/net.ebbwater.cockpit360.plist",
  ]
end
