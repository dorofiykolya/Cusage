cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.11.2"
  sha256 arm:   "0a9fc8c10e1173936510a8b6999ad66024aeece05350288f8b93d982720d764f",
         intel: "0c7c5e120312ed288737d30362e18a66454cad95e42879e45464b1a89fc0eff4"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
