cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.14.0"
  sha256 arm:   "bb76015ca88936c926f015b221eb45561120e14eef8b41cbfeb7f9a379558e6c",
         intel: "d091285c57e0f902cd9f70ad621b97bd2d1872db14cc166269020694c8ce8f43"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
