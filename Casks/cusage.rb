cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.4.0"
  sha256 arm:   "3faf295ffb71ee14f65d1578d31295c1e3f4b7a9b254e5077df4dd254e0f9795",
         intel: "9d4dcf95ea3e89850fc2abbfe819fb6a2cd60f482b53b5ed7d2bcc5f03e5c50d"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
