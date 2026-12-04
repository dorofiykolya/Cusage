cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.9.4"
  sha256 arm:   "c67bd745bbb0bc4710123764b3559fc6c5b5a187e3e5e57589d94f33efc7a50a",
         intel: "cdabe4673b8627f780cbb074af6c6a0d1e1b7c6860130fdf76b5200269ef821b"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
