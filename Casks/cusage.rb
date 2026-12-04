cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.10.0"
  sha256 arm:   "b54a37ebf928d8447d04b272acc3fede9323accc881dc0df8778b7084d022d10",
         intel: "a84c46dba7a3434378649f1c8aa36329042a04d6fc58fc1490943bdb7e973f0f"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
