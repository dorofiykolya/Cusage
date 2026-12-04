cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.14.1"
  sha256 arm:   "1489f37a6ef146d5c23b41c714ce766f904b4ce4b2529b11746b658fcc29f2f1",
         intel: "15da6e976638fb8c63184f40bf2a9d1e2772e9c1c9a8ab9eee0dca39f1cb22e4"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
