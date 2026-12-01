cask "cusage" do
  arch arm: "arm64", intel: "x86_64"

  version "0.1.4"
  sha256 arm:   "f148978ce4023a253495511b5b4a23d67255be28241a7e18890c4508b14db846",
         intel: "4e8286974eb4b77fe3287549251a6b56f84f4411cb61b78371291138126b77e7"

  url "https://github.com/dorofiykolya/Cusage/releases/download/v#{version}/Cusage-#{version}-macos-#{arch}.dmg"
  name "Cusage"
  desc "Local desktop and CLI dashboard for Claude subscription usage"
  homepage "https://github.com/dorofiykolya/Cusage"

  app "Cusage.app"
  binary "#{appdir}/Cusage.app/Contents/MacOS/cusage"
end
