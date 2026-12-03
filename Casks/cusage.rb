cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.6.0"
  sha256 arm:   "2845d326b8fd9c9be5b0721295bc1301b692230cf22a5b564149b84f9341dcfe",
         intel: "1ee919eda6d84e7aca1dc00cf1d840a0241548ab2a477476da7d8d02fbab3441"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
